//! 저수준 입력 훅 스레드 (`WH_KEYBOARD_LL`, `WH_MOUSE_LL`).
//!
//! - 자체 주입 입력(`MAGIC_EXTRA`), 일시 정지, 단축키 녹화 모드, 미매핑(원본 유지) 버튼은
//!   0ms 즉시 `CallNextHookEx`로 통과시킨다.
//! - 매핑된 버튼만 `Correlator`와 초단기 상관 매칭(최대 8ms, 타임아웃 시 fail-open 통과) 후
//!   대상 장치(`1915:1025` 등)로 확인된 경우에만 차단(`return 1`)하고 Action Worker로 위임한다.

use std::cell::RefCell;
use std::ptr;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use crate::actions::{WorkerMsg, MAGIC_EXTRA};
use crate::buttons::{vk_to_button, ButtonId};
use crate::correlator::{CorrKey, HookMouseButton, MatchOutcome, SuppressionState};
use crate::state::AppState;
use crate::win32::{
    self, CallNextHookEx, DispatchMessageW, GetMessageW, GetModuleHandleW, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, KbdLlHookStruct, MsLlHookStruct, Msg,
    HC_ACTION, HHOOK, LPARAM, LRESULT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WPARAM,
};

const CORRELATE_TIMEOUT: Duration = Duration::from_millis(8);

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

pub fn spawn_hook_thread(state: Arc<AppState>) -> Result<HookThreadHandle, String> {
    let _ = HOOK_STATE.set(Arc::clone(&state));
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, String>>();

    let join = thread::Builder::new()
        .name("g10s-ll-hook".to_string())
        .spawn(move || {
            let tid = unsafe { win32::GetCurrentThreadId() };
            let hmod = unsafe { GetModuleHandleW(ptr::null()) };

            let kbd_hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(kbd_ll_proc), hmod, 0) };
            if kbd_hook.is_null() {
                let _ = ready_tx.send(Err(format!(
                    "WH_KEYBOARD_LL 설치 실패 (오류 {})",
                    unsafe { win32::GetLastError() }
                )));
                return;
            }

            let mouse_hook =
                unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_ll_proc), hmod, 0) };
            if mouse_hook.is_null() {
                unsafe {
                    UnhookWindowsHookEx(kbd_hook);
                }
                let _ = ready_tx.send(Err(format!(
                    "WH_MOUSE_LL 설치 실패 (오류 {})",
                    unsafe { win32::GetLastError() }
                )));
                return;
            }

            TL_HOOKS.with(|h| *h.borrow_mut() = (kbd_hook, mouse_hook));

            let _ = ready_tx.send(Ok(tid));

            let mut msg = Msg::default();
            unsafe {
                while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                UnhookWindowsHookEx(kbd_hook);
                UnhookWindowsHookEx(mouse_hook);
            }
            TL_SUPPRESSION.with(|s| s.borrow_mut().clear());
        })
        .map_err(|e| format!("훅 스레드 생성 실패: {}", e))?;

    let tid = ready_rx
        .recv()
        .map_err(|_| "훅 스레드 초기화 응답 대기 실패".to_string())??;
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

    // 이전에 눌림을 삼킨 VK의 key-up은 설정 변경/일시 정지와 무관하게 일관 차단해 키 고착 방지
    if is_up {
        let was_suppressed = TL_SUPPRESSION.with(|s| s.borrow_mut().take_key_up_suppressed(vk));
        if was_suppressed {
            return 1;
        }
    }

    if state.is_paused() || state.is_recording() || !state.hook_mask.contains_vk(vk) {
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    }

    let Some(btn) = vk_to_button(vk) else {
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    };
    let Some(action) = state.get_mapped_action(btn) else {
        return CallNextHookEx(kbd_hook, code, w_param, l_param);
    };

    if is_down {
        match state
            .correlator
            .match_event(CorrKey::KeyDown(vk), CORRELATE_TIMEOUT)
        {
            MatchOutcome::Target => {
                TL_SUPPRESSION.with(|s| s.borrow_mut().record_key_down_suppressed(vk));
                let _ = state.worker_tx.send(WorkerMsg::ExecuteAndLog {
                    button: btn,
                    channel: btn.meta().channel.label_ko().to_string(),
                    raw_code: format!("VK 0x{:02X}", vk),
                    action,
                });
                return 1;
            }
            MatchOutcome::NonTarget | MatchOutcome::TimeoutFailOpen => {
                return CallNextHookEx(kbd_hook, code, w_param, l_param);
            }
        }
    }

    CallNextHookEx(kbd_hook, code, w_param, l_param)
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

    // 눌림을 삼킨 좌/우 버튼의 뗌(특히 WM_RBUTTONUP)까지 일관 차단해 컨텍스트 메뉴 노출 방지
    if !is_down {
        let was_suppressed =
            TL_SUPPRESSION.with(|s| s.borrow_mut().take_mouse_up_suppressed(hook_btn));
        if was_suppressed {
            return 1;
        }
        return CallNextHookEx(mouse_hook, code, w_param, l_param);
    }

    if state.is_paused() || state.is_recording() || !state.hook_mask.contains_mouse(hook_btn) {
        return CallNextHookEx(mouse_hook, code, w_param, l_param);
    }

    let btn = match hook_btn {
        HookMouseButton::Left => ButtonId::MouseLeft,
        HookMouseButton::Right => ButtonId::MouseRight,
    };
    let Some(action) = state.get_mapped_action(btn) else {
        return CallNextHookEx(mouse_hook, code, w_param, l_param);
    };

    match state
        .correlator
        .match_event(CorrKey::MouseDown(hook_btn), CORRELATE_TIMEOUT)
    {
        MatchOutcome::Target => {
            TL_SUPPRESSION.with(|s| s.borrow_mut().record_mouse_down_suppressed(hook_btn));
            let _ = state.worker_tx.send(WorkerMsg::ExecuteAndLog {
                button: btn,
                channel: "Mouse".to_string(),
                raw_code: match hook_btn {
                    HookMouseButton::Left => "Left Click".to_string(),
                    HookMouseButton::Right => "Right Click".to_string(),
                },
                action,
            });
            1
        }
        MatchOutcome::NonTarget | MatchOutcome::TimeoutFailOpen => {
            CallNextHookEx(mouse_hook, code, w_param, l_param)
        }
    }
}
