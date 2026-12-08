//! 동적 On-Demand 저수준 입력 훅 스레드 (`WH_KEYBOARD_LL`, `WH_MOUSE_LL`).
//!
//! - 매핑이 없고 감지 모드가 꺼져 있으면 훅을 아예 설치하지 않아 유휴 CPU/지연 0%를 유지한다.
//! - 마우스 버튼 매핑 및 감지 모드가 없으면 `WH_MOUSE_LL`을 설치하지 않는다.
//! - 자체 주입 입력(`MAGIC_EXTRA`), 일시 정지, 단축키 녹화 모드, 미매핑 버튼은 즉시 통과시킨다.
//! - 채널별 무드라이버 처리:
//!   - Consumer(VK 번역): `RIM_TYPEHID`와 `Correlator`(최대 30ms, 타임아웃 시 fail-open)로 대상 장치만 차단·실행
//!   - Keyboard(`MI_02`): 매핑 시 0ms 즉시 차단·실행(DOWN/UP 일관 억제), 감지 모드에서는 WM_KEYDOWN 통과 후 대상 WM_KEYUP 억제
//!   - Mouse(`MI_03&COL01`): Raw Input `last_active_mouse_is_target` 기반 0ms 즉시 차단·실행 및 감지 모드 클릭/우클릭 억제(UP 후 지연 언훅)

use std::cell::RefCell;
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use crate::actions::{RawCodeLabel, WorkerMsg, MAGIC_EXTRA};
use crate::buttons::{vk_to_button, ButtonChannel, ButtonId};
use crate::correlator::{CorrKey, HookMouseButton, MatchOutcome, SuppressionState};
use crate::state::AppState;
use crate::trigger_engine::{dispatch_trigger_outputs, NativeReplay, TriggerInput};
use crate::win32::{
    self, CallNextHookEx, DispatchMessageW, GetMessageW, GetModuleHandleW, PeekMessageW,
    PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, KbdLlHookStruct,
    MsLlHookStruct, Msg, HC_ACTION, HHOOK, HMODULE, LPARAM, LRESULT, PM_NOREMOVE, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_QUIT,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WPARAM,
};

pub const WM_HOOK_SYNC: u32 = WM_APP + 10;
const CORRELATE_TIMEOUT: Duration = Duration::from_millis(30);
const SUPPRESSION_MAX_AGE: Duration = Duration::from_millis(1500);
const SUPPRESSION_MAX_AGE_MS: u64 = 1500;

static HOOK_STATE: OnceLock<Arc<AppState>> = OnceLock::new();

thread_local! {
    static TL_SUPPRESSION: RefCell<SuppressionState> = RefCell::new(SuppressionState::default());
    static TL_HOOKS: RefCell<(HHOOK, HHOOK)> = const { RefCell::new((ptr::null_mut(), ptr::null_mut())) };
}

pub struct HookThreadHandle {
    thread_id: u32,
    join: Option<thread::JoinHandle<()>>,
}

impl HookThreadHandle {
    pub fn stop(mut self) {
        if self.thread_id != 0 {
            unsafe {
                PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
            }
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn wants_kbd_hook(state: &AppState) -> bool {
    !state.is_paused()
        && !state.is_recording()
        && (state.hook_mask.any_vk() || state.is_learn_mode())
}

fn wants_mouse_hook(state: &AppState) -> bool {
    !state.is_paused()
        && !state.is_recording()
        && (state.hook_mask.any_mouse() || state.is_learn_mode())
}

#[inline]
pub(crate) fn is_direct_keyboard_button(btn: ButtonId) -> bool {
    btn.meta().channel == ButtonChannel::Keyboard
}

fn sync_hooks(state: &AppState, hmod: HMODULE) -> Result<(), String> {
    let want_kbd = wants_kbd_hook(state)
        || TL_SUPPRESSION.with(|s| s.borrow_mut().has_suppressed_keys(SUPPRESSION_MAX_AGE))
        || state.has_recent_target_key_down(SUPPRESSION_MAX_AGE_MS);
    let want_mouse = wants_mouse_hook(state)
        || TL_SUPPRESSION.with(|s| s.borrow_mut().has_suppressed_mouse(SUPPRESSION_MAX_AGE))
        || state.has_recent_target_mouse_down(SUPPRESSION_MAX_AGE_MS);

    TL_HOOKS.with(|cell| {
        let (mut kbd_hook, mut mouse_hook) = *cell.borrow();

        if want_kbd && kbd_hook.is_null() {
            let h = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(kbd_ll_proc), hmod, 0) };
            if h.is_null() {
                return Err(format!(
                    "WH_KEYBOARD_LL install failed (error {})",
                    unsafe { win32::GetLastError() }
                ));
            }
            kbd_hook = h;
        } else if !want_kbd && !kbd_hook.is_null() {
            unsafe {
                UnhookWindowsHookEx(kbd_hook);
            }
            kbd_hook = ptr::null_mut();
            TL_SUPPRESSION.with(|s| s.borrow_mut().clear_keys());
        }

        if want_mouse && mouse_hook.is_null() {
            let h = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_ll_proc), hmod, 0) };
            if h.is_null() {
                return Err(format!(
                    "WH_MOUSE_LL install failed (error {})",
                    unsafe { win32::GetLastError() }
                ));
            }
            mouse_hook = h;
        } else if !want_mouse && !mouse_hook.is_null() {
            unsafe {
                UnhookWindowsHookEx(mouse_hook);
            }
            mouse_hook = ptr::null_mut();
            TL_SUPPRESSION.with(|s| s.borrow_mut().clear_mouse());
        }

        *cell.borrow_mut() = (kbd_hook, mouse_hook);
        Ok(())
    })
}

pub fn spawn_hook_thread(state: Arc<AppState>) -> Result<HookThreadHandle, String> {
    let _ = HOOK_STATE.set(Arc::clone(&state));
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, String>>();

    let join = thread::Builder::new()
        .name("g10s-ll-hook".to_string())
        .spawn(move || {
            let tid = unsafe { win32::GetCurrentThreadId() };
            unsafe {
                let mut init_msg = Msg::default();
                PeekMessageW(&mut init_msg, ptr::null_mut(), 0, 0, PM_NOREMOVE);
            }
            let hmod = unsafe { GetModuleHandleW(ptr::null()) };
            state.hook_thread_id.store(tid, Ordering::Release);

            if let Err(e) = sync_hooks(&state, hmod) {
                TL_HOOKS.with(|cell| {
                    let (kh, mh) = *cell.borrow();
                    unsafe {
                        if !kh.is_null() {
                            UnhookWindowsHookEx(kh);
                        }
                        if !mh.is_null() {
                            UnhookWindowsHookEx(mh);
                        }
                    }
                    *cell.borrow_mut() = (ptr::null_mut(), ptr::null_mut());
                });
                state.hook_thread_id.store(0, Ordering::Release);
                let _ = ready_tx.send(Err(e));
                return;
            }

            let _ = ready_tx.send(Ok(tid));

            let mut msg = Msg::default();
            unsafe {
                while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOOK_SYNC {
                        if let Err(err_msg) = sync_hooks(&state, hmod) {
                            let _ = state.worker_tx.send(WorkerMsg::LogOnlyOwned {
                                button: None,
                                channel: "Hook",
                                raw_code: err_msg,
                                is_target: false,
                                applied_action: "Hook Install Failed",
                            });
                        }
                        continue;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            TL_HOOKS.with(|cell| {
                let (kh, mh) = *cell.borrow();
                unsafe {
                    if !kh.is_null() {
                        UnhookWindowsHookEx(kh);
                    }
                    if !mh.is_null() {
                        UnhookWindowsHookEx(mh);
                    }
                }
                *cell.borrow_mut() = (ptr::null_mut(), ptr::null_mut());
            });
            TL_SUPPRESSION.with(|s| s.borrow_mut().clear());
            state.hook_thread_id.store(0, Ordering::Release);
        })
        .map_err(|e| format!("Failed to spawn hook thread: {}", e))?;

    let tid = ready_rx
        .recv()
        .map_err(|_| "Timed out waiting for hook thread initialization".to_string())??;
    Ok(HookThreadHandle {
        thread_id: tid,
        join: Some(join),
    })
}

unsafe extern "system" fn kbd_ll_proc(code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    let kbd_hook = TL_HOOKS.with(|h| h.borrow().0);
    if code != HC_ACTION || l_param == 0 {
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    }

    let info = &*(l_param as *const KbdLlHookStruct);
    if info.dw_extra_info == MAGIC_EXTRA {
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    }

    let Some(state) = HOOK_STATE.get() else {
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    };

    let vk = info.vk_code as u16;
    let msg_u32 = w_param as u32;
    let is_down = msg_u32 == WM_KEYDOWN || msg_u32 == WM_SYSKEYDOWN;
    let is_up = msg_u32 == WM_KEYUP || msg_u32 == WM_SYSKEYUP;

    if !is_down && !is_up {
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    }

    // 이전에 눌림을 삼킨 VK(또는 Learn Mode 대상 키)의 key-up은 설정 변경/감지 종료와 무관하게 일관 차단해 키 고착/컨텍스트 메뉴 노출 방지
    if is_up {
        let was_suppressed = TL_SUPPRESSION.with(|s| s.borrow_mut().take_key_up_suppressed(vk));
        let was_learn_target = state.take_target_key_down(vk, SUPPRESSION_MAX_AGE_MS);
        if was_suppressed {
            if let Some(btn) = vk_to_button(vk) {
                let outs = state.trigger_engine.handle_up(btn);
                dispatch_trigger_outputs(&state.worker_tx, outs);
            }
        }
        if was_suppressed || was_learn_target {
            if !wants_kbd_hook(state) {
                PostThreadMessageW(win32::GetCurrentThreadId(), WM_HOOK_SYNC, 0, 0);
            }
            return 1;
        }
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    }

    if state.is_paused() || state.is_recording() {
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    }

    let learn = state.is_learn_mode();
    if !learn && !state.hook_mask.contains_vk(vk) {
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    }

    let Some(btn) = vk_to_button(vk) else {
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    };

    if is_direct_keyboard_button(btn) {
        if state.is_mi02_winusb_active() {
            // WinUSB가 MI_02 인터페이스를 독점 점유 중인 경우 일반 키보드의 해당 VK는 100% 통과시킨다.
            return CallNextHookEx(kbd_hook, code, w_param, l_param);
        }
        if learn {
            // Learn Mode에서는 WM_KEYDOWN을 통과시켜 Raw Input(WM_INPUT)이 hDevice와 함께 도착하도록 두고
            // 대상 장치 입력인 경우 raw_input.rs가 mark_target_key_down(vk)를 설정해 WM_KEYUP을 차단한다.
            return CallNextHookEx(kbd_hook, code, w_param, l_param);
        }
        let triggers = state.get_button_triggers(btn);
        if !triggers.has_any() {
            return CallNextHookEx(kbd_hook, code, w_param, l_param);
        }
        TL_SUPPRESSION.with(|s| s.borrow_mut().record_key_down_suppressed(vk));
        let input = TriggerInput {
            channel: btn.meta().channel.label_en(),
            raw_code: RawCodeLabel::Vk(vk),
            native_replay: NativeReplay::Key(vk),
        };
        let outs = state.trigger_engine.handle_down(
            btn,
            input,
            &triggers,
            state.timing_config(),
        );
        dispatch_trigger_outputs(&state.worker_tx, outs);
        return 1;
    }

    if learn {
        // Consumer(VK 번역) 버튼 감지 중에는 기존 매핑을 실행하지 않고 리모컨 입력만 삼켜 GUI 창 이탈 방지
        match state
            .correlator
            .match_event(CorrKey::KeyDown(vk), CORRELATE_TIMEOUT)
        {
            MatchOutcome::Target => {
                TL_SUPPRESSION.with(|s| s.borrow_mut().record_key_down_suppressed(vk));
                return 1;
            }
            MatchOutcome::TimeoutFailOpen => {
                let _ = state.worker_tx.send(WorkerMsg::LogOnly {
                    button: Some(btn),
                    channel: btn.meta().channel.label_en(),
                    raw_code: RawCodeLabel::Vk(vk),
                    is_target: false,
                    applied_action: "Correlation Timeout (Passthrough)",
                });
            }
            MatchOutcome::NonTarget => {}
        }
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    }

    let triggers = state.get_button_triggers(btn);
    if !triggers.has_any() {
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    }

    match state
        .correlator
        .match_event(CorrKey::KeyDown(vk), CORRELATE_TIMEOUT)
    {
        MatchOutcome::Target => {
            TL_SUPPRESSION.with(|s| s.borrow_mut().record_key_down_suppressed(vk));
            let input = TriggerInput {
                channel: btn.meta().channel.label_en(),
                raw_code: RawCodeLabel::Vk(vk),
                native_replay: NativeReplay::Key(vk),
            };
            let outs = state.trigger_engine.handle_down(
                btn,
                input,
                &triggers,
                state.timing_config(),
            );
            dispatch_trigger_outputs(&state.worker_tx, outs);
            1
        }
        MatchOutcome::TimeoutFailOpen => {
            let _ = state.worker_tx.send(WorkerMsg::LogOnly {
                button: Some(btn),
                channel: btn.meta().channel.label_en(),
                raw_code: RawCodeLabel::Vk(vk),
                is_target: false,
                applied_action: "Correlation Timeout (Passthrough)",
            });
            CallNextHookEx(kbd_hook, code, w_param, l_param)
        }
        MatchOutcome::NonTarget => CallNextHookEx(kbd_hook, code, w_param, l_param),
    }
}

unsafe extern "system" fn mouse_ll_proc(code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    let mouse_hook = TL_HOOKS.with(|h| h.borrow().1);
    if code != HC_ACTION || l_param == 0 {
        return CallNextHookEx(mouse_hook, code, w_param, l_param);
    }

    let msg_u32 = w_param as u32;
    let (hook_btn, is_down) = match msg_u32 {
        WM_LBUTTONDOWN => (HookMouseButton::Left, true),
        WM_LBUTTONUP => (HookMouseButton::Left, false),
        WM_RBUTTONDOWN => (HookMouseButton::Right, true),
        WM_RBUTTONUP => (HookMouseButton::Right, false),
        _ => return CallNextHookEx(mouse_hook, code, w_param, l_param),
    };

    let info = &*(l_param as *const MsLlHookStruct);
    if info.dw_extra_info == MAGIC_EXTRA {
        return CallNextHookEx(mouse_hook, code, w_param, l_param);
    }

    let Some(state) = HOOK_STATE.get() else {
        return CallNextHookEx(mouse_hook, code, w_param, l_param);
    };

    // 눌림을 삼킨 좌/우 버튼의 뗌(특히 WM_RBUTTONUP)까지 일관 차단해 컨텍스트 메뉴 노출 방지 후 즉시 언훅 동기화
    if !is_down {
        let was_suppressed =
            TL_SUPPRESSION.with(|s| s.borrow_mut().take_mouse_up_suppressed(hook_btn));
        let was_learn_target = state.take_target_mouse_down(hook_btn, SUPPRESSION_MAX_AGE_MS);
        if was_suppressed {
            let btn = match hook_btn {
                HookMouseButton::Left => ButtonId::MouseLeft,
                HookMouseButton::Right => ButtonId::MouseRight,
            };
            let outs = state.trigger_engine.handle_up(btn);
            dispatch_trigger_outputs(&state.worker_tx, outs);
        }
        if was_suppressed || was_learn_target {
            if !wants_mouse_hook(state) {
                PostThreadMessageW(win32::GetCurrentThreadId(), WM_HOOK_SYNC, 0, 0);
            }
            return 1;
        }
        return CallNextHookEx(mouse_hook, code, w_param, l_param);
    }

    if state.is_paused() || state.is_recording() {
        return CallNextHookEx(mouse_hook, code, w_param, l_param);
    }

    let learn = state.is_learn_mode();
    if !learn && !state.hook_mask.contains_mouse(hook_btn) {
        return CallNextHookEx(mouse_hook, code, w_param, l_param);
    }

    if !state.last_active_mouse_is_target() {
        return CallNextHookEx(mouse_hook, code, w_param, l_param);
    }

    let btn = match hook_btn {
        HookMouseButton::Left => ButtonId::MouseLeft,
        HookMouseButton::Right => ButtonId::MouseRight,
    };
    let raw_code = match hook_btn {
        HookMouseButton::Left => RawCodeLabel::Static("Left Click"),
        HookMouseButton::Right => RawCodeLabel::Static("Right Click"),
    };

    if learn {
        TL_SUPPRESSION.with(|s| s.borrow_mut().record_mouse_down_suppressed(hook_btn));
        let _ = state.worker_tx.send(WorkerMsg::LogOnly {
            button: Some(btn),
            channel: "Mouse",
            raw_code,
            is_target: true,
            applied_action: "Button Detected",
        });
        return 1;
    }

    let triggers = state.get_button_triggers(btn);
    if !triggers.has_any() {
        return CallNextHookEx(mouse_hook, code, w_param, l_param);
    }

    TL_SUPPRESSION.with(|s| s.borrow_mut().record_mouse_down_suppressed(hook_btn));
    let input = TriggerInput {
        channel: "Mouse",
        raw_code,
        native_replay: NativeReplay::Mouse(hook_btn),
    };
    let outs = state
        .trigger_engine
        .handle_down(btn, input, &triggers, state.timing_config());
    dispatch_trigger_outputs(&state.worker_tx, outs);
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_keyboard_channel_intercepts_mi02_buttons_only() {
        assert!(is_direct_keyboard_button(ButtonId::KeyMenu));
        assert!(is_direct_keyboard_button(ButtonId::KeyDel));
        assert!(is_direct_keyboard_button(ButtonId::KeyUp));
        assert!(is_direct_keyboard_button(ButtonId::KeyPgUp));
        assert!(is_direct_keyboard_button(ButtonId::KeyPgDn));

        assert!(!is_direct_keyboard_button(ButtonId::ConsumerBackShort));
        assert!(!is_direct_keyboard_button(ButtonId::ConsumerBackLong));
        assert!(!is_direct_keyboard_button(ButtonId::ConsumerMic));
        assert!(!is_direct_keyboard_button(ButtonId::MouseLeft));
        assert!(!is_direct_keyboard_button(ButtonId::MouseRight));
    }
}
