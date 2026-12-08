//! 전용 Raw Input 스레드 (`HWND_MESSAGE` + `RegisterRawInputDevices` with `RIDEV_INPUTSINK`).
//!
//! - Keyboard (0x01/0x06), Mouse (0x01/0x02), Consumer Control (0x0C/0x01) 구독
//! - `hDevice`별 대상 장치 여부 및 Preparsed Data 캐시
//! - 미번역 Consumer(마이크 0x00CF, OK 0x0041)는 훅 없이 직접 Action Worker로 디스패치
//! - 번역 Consumer(0x0224, 0x0223, 0x00CD, 0x00E2, 0x00E9, 0x00EA) 및 키보드/마우스는 Correlator에 푸시

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;

use crate::actions::{RawCodeLabel, WorkerMsg, MAGIC_EXTRA};
use crate::buttons::{
    consumer_usage_to_button, consumer_usage_to_translated_vk, vk_to_button, ButtonChannel,
    ButtonId,
};
use crate::correlator::{CorrKey, HookMouseButton};
use crate::device_match::{extract_vid_pid_from_path, matches_target, VidPid};
use crate::hid_parser::{parse_consumer_report, ConsumerStateTracker};
use crate::state::AppState;
use crate::trigger_engine::{dispatch_trigger_outputs, NativeReplay, TriggerInput};
use crate::win32::{
    self, DefWindowProcW, DestroyWindow, GetMessageW, GetModuleHandleW, GetRawInputData,
    HidPGetUsagesExFn, Msg, PostThreadMessageW, RawInputDevice, RawInputHeader, RawKeyboard,
    RawMouse, RegisterClassExW, RegisterRawInputDevices, UsageAndPage, WndClassExW, GIDC_ARRIVAL,
    GIDC_REMOVAL, HANDLE, HIDP_INPUT, HIDP_STATUS_BUFFER_TOO_SMALL, HIDP_STATUS_SUCCESS, HWND,
    HWND_MESSAGE, LPARAM, LRESULT, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEHID,
    RIM_TYPEKEYBOARD, RIM_TYPEMOUSE, RI_KEY_BREAK, RI_MOUSE_LEFT_BUTTON_DOWN,
    RI_MOUSE_RIGHT_BUTTON_DOWN, WM_APP, WM_DESTROY, WM_INPUT, WM_INPUT_DEVICE_CHANGE, WM_QUIT,
    WPARAM,
};

pub const WM_RAW_PREWARM: u32 = WM_APP + 11;

struct CachedDevice {
    is_target: bool,
    preparsed: Option<Vec<u8>>,
    generation: u64,
}

struct RawContext {
    state: Arc<AppState>,
    hidp_fn: Option<HidPGetUsagesExFn>,
    device_cache: HashMap<usize, CachedDevice>,
    cached_generation: u64,
    consumer_tracker: ConsumerStateTracker,
    raw_buf: Vec<u8>,
    usage_buf: Vec<UsageAndPage>,
}

thread_local! {
    static TL_RAW_CTX: RefCell<Option<RawContext>> = const { RefCell::new(None) };
}

pub struct RawInputThreadHandle {
    thread_id: u32,
    join: Option<thread::JoinHandle<()>>,
}

impl RawInputThreadHandle {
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

pub fn spawn_raw_input_thread(state: Arc<AppState>) -> Result<RawInputThreadHandle, String> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, String>>();

    let join = thread::Builder::new()
        .name("g10s-raw-input".to_string())
        .spawn(move || {
            let tid = unsafe { win32::GetCurrentThreadId() };
            let hidp_fn = win32::load_hidp_get_usages_ex();
            let init_gen = state.device_cache_generation.load(Ordering::Acquire);
            TL_RAW_CTX.with(|cell| {
                *cell.borrow_mut() = Some(RawContext {
                    state: Arc::clone(&state),
                    hidp_fn,
                    device_cache: HashMap::new(),
                    cached_generation: init_gen,
                    consumer_tracker: ConsumerStateTracker::default(),
                    raw_buf: vec![0u8; 512],
                    usage_buf: vec![UsageAndPage::default(); 32],
                });
            });

            let hwnd = match create_message_window() {
                Ok(h) => h,
                Err(e) => {
                    TL_RAW_CTX.with(|cell| *cell.borrow_mut() = None);
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };

            if let Err(e) = register_raw_devices(hwnd) {
                unsafe {
                    DestroyWindow(hwnd);
                }
                TL_RAW_CTX.with(|cell| *cell.borrow_mut() = None);
                let _ = ready_tx.send(Err(e));
                return;
            }

            state.raw_hwnd.store(hwnd as u64, Ordering::Release);
            TL_RAW_CTX.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ctx) = guard.as_mut() {
                        prewarm_device_cache(ctx);
                    }
                }
            });

            let _ = ready_tx.send(Ok(tid));

            let mut msg = Msg::default();
            unsafe {
                while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                    win32::TranslateMessage(&msg);
                    win32::DispatchMessageW(&msg);
                }
                state.raw_hwnd.store(0, Ordering::Release);
                DestroyWindow(hwnd);
            }

            TL_RAW_CTX.with(|cell| *cell.borrow_mut() = None);
        })
        .map_err(|e| format!("Failed to spawn Raw Input thread: {}", e))?;

    let tid = ready_rx
        .recv()
        .map_err(|_| "Timed out waiting for Raw Input thread initialization".to_string())??;
    Ok(RawInputThreadHandle {
        thread_id: tid,
        join: Some(join),
    })
}

fn create_message_window() -> Result<HWND, String> {
    unsafe {
        let hinst = GetModuleHandleW(ptr::null());
        let cls_name = win32::to_wide("G10SRemapper_RawInputSink");
        let wc = WndClassExW {
            cb_size: std::mem::size_of::<WndClassExW>() as u32,
            style: 0,
            lpfn_wnd_proc: Some(raw_wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance: hinst,
            h_icon: ptr::null_mut(),
            h_cursor: ptr::null_mut(),
            hbr_background: ptr::null_mut(),
            lpsz_menu_name: ptr::null(),
            lpsz_class_name: cls_name.as_ptr(),
            h_icon_sm: ptr::null_mut(),
        };
        RegisterClassExW(&wc);

        let win_name = win32::to_wide("G10SRawSink");
        let hwnd = win32::CreateWindowExW(
            0,
            cls_name.as_ptr(),
            win_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            Err("Failed to create HWND_MESSAGE Raw Input window".to_string())
        } else {
            Ok(hwnd)
        }
    }
}

fn register_raw_devices(hwnd: HWND) -> Result<(), String> {
    let flags = RIDEV_INPUTSINK | RIDEV_DEVNOTIFY;
    let devices = [
        // Keyboard (0x01 / 0x06)
        RawInputDevice {
            us_usage_page: 0x01,
            us_usage: 0x06,
            dw_flags: flags,
            hwnd_target: hwnd,
        },
        // Mouse (0x01 / 0x02)
        RawInputDevice {
            us_usage_page: 0x01,
            us_usage: 0x02,
            dw_flags: flags,
            hwnd_target: hwnd,
        },
        // Consumer Control (0x0C / 0x01)
        RawInputDevice {
            us_usage_page: 0x0C,
            us_usage: 0x01,
            dw_flags: flags,
            hwnd_target: hwnd,
        },
    ];
    let ok = unsafe {
        RegisterRawInputDevices(
            devices.as_ptr(),
            devices.len() as u32,
            std::mem::size_of::<RawInputDevice>() as u32,
        )
    };
    if ok == 0 {
        Err(format!(
            "RegisterRawInputDevices failed (error {})",
            unsafe { win32::GetLastError() }
        ))
    } else {
        Ok(())
    }
}

unsafe extern "system" fn raw_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    match msg {
        WM_INPUT => {
            TL_RAW_CTX.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ctx) = guard.as_mut() {
                        handle_wm_input(ctx, l_param as HANDLE);
                    }
                }
            });
            0
        }
        WM_RAW_PREWARM => {
            TL_RAW_CTX.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ctx) = guard.as_mut() {
                        prewarm_device_cache(ctx);
                    }
                }
            });
            0
        }
        WM_INPUT_DEVICE_CHANGE => {
            TL_RAW_CTX.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ctx) = guard.as_mut() {
                        let hdev = l_param as usize;
                        ctx.device_cache.remove(&hdev);
                        ctx.consumer_tracker.clear_device(hdev);
                        if w_param == GIDC_REMOVAL {
                            ctx.state.correlator.clear_all();
                            ctx.state.trigger_engine.cancel_all();
                            ctx.state.set_last_active_mouse_is_target(false);
                        }
                        if w_param == GIDC_ARRIVAL || w_param == GIDC_REMOVAL {
                            ctx.state.refresh_devices();
                            prewarm_device_cache(ctx);
                        }
                    }
                }
            });
            0
        }
        WM_DESTROY => 0,
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

fn ensure_device_cached_parts<'a>(
    state: &AppState,
    device_cache: &'a mut HashMap<usize, CachedDevice>,
    h_device: HANDLE,
) -> &'a CachedDevice {
    let key = h_device as usize;
    let cur_gen = state.device_cache_generation.load(Ordering::Acquire);
    let needs_refresh = match device_cache.get(&key) {
        Some(c) => c.generation != cur_gen,
        None => true,
    };

    if needs_refresh {
        let targets = state.target_vid_pids.read().unwrap().clone();
        let path = win32::get_raw_input_device_name(h_device).unwrap_or_default();
        let dev_info = win32::get_raw_input_device_info(h_device);
        let hid_vp = dev_info.and_then(|info| {
            if info.dw_type == RIM_TYPEHID {
                unsafe {
                    let h = info.data.hid;
                    if h.dw_vendor_id != 0 || h.dw_product_id != 0 {
                        Some(VidPid {
                            vid: (h.dw_vendor_id & 0xFFFF) as u16,
                            pid: (h.dw_product_id & 0xFFFF) as u16,
                        })
                    } else {
                        None
                    }
                }
            } else {
                None
            }
        });
        let is_target = matches_target(&path, hid_vp, &targets)
            || extract_vid_pid_from_path(&path)
                .map(|vp| targets.contains(&vp))
                .unwrap_or(false);

        let is_hid = dev_info.map(|i| i.dw_type == RIM_TYPEHID).unwrap_or(true);
        let preparsed = if is_hid {
            win32::get_raw_input_preparsed_data(h_device)
        } else {
            None
        };

        device_cache.insert(
            key,
            CachedDevice {
                is_target,
                preparsed,
                generation: cur_gen,
            },
        );
    }

    device_cache.get(&key).unwrap()
}

fn prewarm_device_cache(ctx: &mut RawContext) {
    let raw_list = win32::get_raw_input_device_list();
    for item in raw_list {
        if !item.h_device.is_null() {
            let _ = ensure_device_cached_parts(&ctx.state, &mut ctx.device_cache, item.h_device);
        }
    }
    ctx.cached_generation = ctx
        .state
        .device_cache_generation
        .load(Ordering::Acquire);
}

fn handle_wm_input(ctx: &mut RawContext, h_raw_input: HANDLE) {
    let hdr_size = std::mem::size_of::<RawInputHeader>() as u32;
    let mut size: u32 = ctx.raw_buf.len() as u32;
    let mut copied = unsafe {
        GetRawInputData(
            h_raw_input,
            RID_INPUT,
            ctx.raw_buf.as_mut_ptr() as *mut c_void,
            &mut size,
            hdr_size,
        )
    };
    if copied == u32::MAX && (size as usize) > ctx.raw_buf.len() && (size as usize) <= 65_536 {
        ctx.raw_buf.resize(size as usize, 0);
        copied = unsafe {
            GetRawInputData(
                h_raw_input,
                RID_INPUT,
                ctx.raw_buf.as_mut_ptr() as *mut c_void,
                &mut size,
                hdr_size,
            )
        };
    }
    if copied == u32::MAX || (copied as usize) < std::mem::size_of::<RawInputHeader>() {
        return;
    }

    let hdr = unsafe { *(ctx.raw_buf.as_ptr() as *const RawInputHeader) };
    let payload_offset = std::mem::size_of::<RawInputHeader>();

    match hdr.dw_type {
        RIM_TYPEMOUSE => {
            if (copied as usize) < payload_offset + std::mem::size_of::<RawMouse>() {
                return;
            }
            let ms = unsafe { *(ctx.raw_buf[payload_offset..].as_ptr() as *const RawMouse) };
            if hdr.h_device.is_null() && ms.ul_extra_information == MAGIC_EXTRA as u32 {
                return;
            }
            let flags = ms.us_button_flags;
            let left_down = (flags & RI_MOUSE_LEFT_BUTTON_DOWN) != 0;
            let right_down = (flags & RI_MOUSE_RIGHT_BUTTON_DOWN) != 0;
            let learn = ctx.state.is_learn_mode();
            let track_mouse = learn || ctx.state.hook_mask.any_mouse();
            // 마우스 매핑과 감지 모드가 모두 비활성일 때는 이동/휠/뗌을 0ns 즉시 반환
            if !track_mouse && !left_down && !right_down {
                return;
            }

            let is_target = !hdr.h_device.is_null()
                && ensure_device_cached_parts(&ctx.state, &mut ctx.device_cache, hdr.h_device)
                    .is_target;
            if ctx.cached_generation != ctx.state.device_cache_generation.load(Ordering::Acquire) {
                ctx.state.notify_raw_prewarm();
            }
            if track_mouse {
                ctx.state.set_last_active_mouse_is_target(is_target);
            }
            let paused = ctx.state.is_paused();
            let recording = ctx.state.is_recording();

            if left_down && is_target {
                if learn && !paused && !recording {
                    ctx.state.mark_target_mouse_down(HookMouseButton::Left);
                }
                handle_target_mouse_down(ctx, ButtonId::MouseLeft, "Left Down", paused, learn);
            }
            if right_down && is_target {
                if learn && !paused && !recording {
                    ctx.state.mark_target_mouse_down(HookMouseButton::Right);
                }
                handle_target_mouse_down(
                    ctx,
                    ButtonId::MouseRight,
                    "Right Down",
                    paused,
                    learn,
                );
            }
        }
        RIM_TYPEKEYBOARD => {
            if (copied as usize) < payload_offset + std::mem::size_of::<RawKeyboard>() {
                return;
            }
            let kb = unsafe { *(ctx.raw_buf[payload_offset..].as_ptr() as *const RawKeyboard) };
            if hdr.h_device.is_null() && kb.extra_information == MAGIC_EXTRA as u32 {
                return;
            }
            let vk = kb.v_key;
            if vk == 0 || vk == 0xFF {
                return;
            }
            let is_up = (kb.flags & RI_KEY_BREAK) != 0;
            if is_up {
                return;
            }

            let paused = ctx.state.is_paused();
            let recording = ctx.state.is_recording();
            let learn = ctx.state.is_learn_mode();
            let is_target = !hdr.h_device.is_null()
                && ensure_device_cached_parts(&ctx.state, &mut ctx.device_cache, hdr.h_device)
                    .is_target;
            if ctx.cached_generation != ctx.state.device_cache_generation.load(Ordering::Acquire) {
                ctx.state.notify_raw_prewarm();
            }

            let is_consumer_vk = vk_to_button(vk)
                .map(|b| !matches!(b.meta().channel, ButtonChannel::Keyboard))
                .unwrap_or(false);
            if !paused
                && !recording
                && is_consumer_vk
                && (learn || ctx.state.hook_mask.contains_vk(vk))
            {
                ctx.state
                    .correlator
                    .push_raw_event(CorrKey::KeyDown(vk), is_target);
            }

            if !is_target {
                return;
            }

            if let Some(btn) = vk_to_button(vk) {
                if learn && !paused && !recording {
                    if btn.meta().channel == ButtonChannel::Keyboard {
                        ctx.state.mark_target_key_down(vk);
                    }
                    let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnly {
                        button: Some(btn),
                        channel: "Keyboard",
                        raw_code: RawCodeLabel::Vk(vk),
                        is_target: true,
                        applied_action: "Button Detected",
                    });
                } else if paused || !ctx.state.has_any_trigger(btn) {
                    let applied = if paused {
                        "Paused (Passthrough)"
                    } else {
                        "Passthrough"
                    };
                    let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnly {
                        button: Some(btn),
                        channel: "Keyboard",
                        raw_code: RawCodeLabel::Vk(vk),
                        is_target: true,
                        applied_action: applied,
                    });
                }
            } else {
                let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnlyOwned {
                    button: None,
                    channel: "Keyboard",
                    raw_code: format!("VK 0x{:02X} (Unmapped Key)", vk),
                    is_target: true,
                    applied_action: "Passthrough",
                });
            }
        }
        RIM_TYPEHID => {
            if (copied as usize) < payload_offset + 8 {
                return;
            }
            let dw_size_hid = u32::from_le_bytes(
                ctx.raw_buf[payload_offset..payload_offset + 4]
                    .try_into()
                    .unwrap(),
            ) as usize;
            let dw_count = u32::from_le_bytes(
                ctx.raw_buf[payload_offset + 4..payload_offset + 8]
                    .try_into()
                    .unwrap(),
            ) as usize;
            let data_start = payload_offset + 8;
            if dw_size_hid == 0 || dw_count == 0 {
                return;
            }
            let needed = match dw_size_hid.checked_mul(dw_count) {
                Some(n) => n,
                None => return,
            };
            if (copied as usize) < data_start + needed {
                return;
            }

            let is_target = if hdr.h_device.is_null() {
                false
            } else {
                ensure_device_cached_parts(&ctx.state, &mut ctx.device_cache, hdr.h_device).is_target
            };
            let paused = ctx.state.is_paused();
            let recording = ctx.state.is_recording();
            let learn = ctx.state.is_learn_mode();
            let hidp_fn = ctx.hidp_fn;

            for idx in 0..dw_count {
                let s = data_start + idx * dw_size_hid;
                let e = s + dw_size_hid;

                let usages = {
                    let preparsed = ctx
                        .device_cache
                        .get(&(hdr.h_device as usize))
                        .and_then(|c| c.preparsed.as_deref());
                    extract_consumer_usages(
                        hidp_fn,
                        preparsed,
                        &ctx.raw_buf[s..e],
                        &mut ctx.usage_buf,
                    )
                };
                let transition = ctx
                    .consumer_tracker
                    .update(hdr.h_device as usize, &usages);

                for rel in transition.released {
                    if is_target {
                        if let Some(vk) = consumer_usage_to_translated_vk(rel) {
                            ctx.state.correlator.set_target_consumer_held(vk, false);
                        } else if !paused && !recording && !learn {
                            if let Some(btn) = consumer_usage_to_button(rel) {
                                let outs = ctx.state.trigger_engine.handle_up(btn);
                                dispatch_trigger_outputs(&ctx.state.worker_tx, outs);
                            }
                        }
                    }
                }

                for prs in transition.pressed {
                    let translated_vk = consumer_usage_to_translated_vk(prs);
                    if let Some(vk) = translated_vk {
                        if is_target {
                            ctx.state.correlator.set_target_consumer_held(vk, true);
                        }
                        if !paused && !recording && (learn || ctx.state.hook_mask.contains_vk(vk)) {
                            ctx.state
                                .correlator
                                .push_raw_event(CorrKey::KeyDown(vk), is_target);
                        }
                    }

                    if !is_target {
                        continue;
                    }

                    let raw_hex = format_hex_bytes(&ctx.raw_buf[s..e]);

                    if let Some(btn) = consumer_usage_to_button(prs) {
                        if learn && !paused && !recording {
                            let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnlyOwned {
                                button: Some(btn),
                                channel: if translated_vk.is_none() {
                                    "Consumer (Raw HID)"
                                } else {
                                    "Consumer (VK)"
                                },
                                raw_code: format!("0x{:04X} [{}]", prs, raw_hex),
                                is_target: true,
                                applied_action: "Button Detected",
                            });
                            continue;
                        }

                        if translated_vk.is_none() {
                            // Windows 미번역 Consumer (2.4G 마이크 0x00CF, OK 자이로 OFF 0x0041)
                            // -> 훅 없이 직접 다중 트리거 엔진 및 Action Worker로 디스패치
                            let triggers = ctx.state.get_button_triggers(btn);
                            if paused || recording {
                                let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnlyOwned {
                                    button: Some(btn),
                                    channel: "Consumer (Raw HID)",
                                    raw_code: format!("0x{:04X} [{}]", prs, raw_hex),
                                    is_target: true,
                                    applied_action: if paused {
                                        "Paused (Ignored)"
                                    } else {
                                        "Recording Shortcut (Ignored)"
                                    },
                                });
                            } else if triggers.has_any() {
                                let input = TriggerInput {
                                    channel: "Consumer (Raw HID)",
                                    raw_code: RawCodeLabel::Owned(format!(
                                        "0x{:04X} [{}]",
                                        prs, raw_hex
                                    )),
                                    native_replay: NativeReplay::ConsumerRaw,
                                };
                                let outs = ctx.state.trigger_engine.handle_down(
                                    btn,
                                    input,
                                    &triggers,
                                    ctx.state.timing_config(),
                                );
                                dispatch_trigger_outputs(&ctx.state.worker_tx, outs);
                            } else {
                                let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnlyOwned {
                                    button: Some(btn),
                                    channel: "Consumer (Raw HID)",
                                    raw_code: format!("0x{:04X} [{}]", prs, raw_hex),
                                    is_target: true,
                                    applied_action: "Passthrough",
                                });
                            }
                        } else {
                            // Windows 번역 Consumer (0x0221 BLE 마이크, 0x0224, 0x0223, 0x00CD, 0x00E2, 0x00E9, 0x00EA)
                            if paused || !ctx.state.has_any_trigger(btn) {
                                let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnlyOwned {
                                    button: Some(btn),
                                    channel: "Consumer (VK)",
                                    raw_code: format!("0x{:04X} [{}]", prs, raw_hex),
                                    is_target: true,
                                    applied_action: if paused {
                                        "Paused (Passthrough)"
                                    } else {
                                        "Passthrough"
                                    },
                                });
                            }
                        }
                    } else {
                        let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnlyOwned {
                            button: None,
                            channel: "Consumer",
                            raw_code: format!("0x{:04X} [{}]", prs, raw_hex),
                            is_target: true,
                            applied_action: "Passthrough",
                        });
                    }
                }
            }
        }
        _ => {}
    }
}

fn handle_target_mouse_down(
    ctx: &RawContext,
    btn: ButtonId,
    raw_code: &'static str,
    paused: bool,
    learn: bool,
) {
    if learn && !paused && !ctx.state.is_recording() {
        let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnly {
            button: Some(btn),
            channel: "Mouse",
            raw_code: RawCodeLabel::Static(raw_code),
            is_target: true,
            applied_action: "Button Detected",
        });
    } else if paused || !ctx.state.has_any_trigger(btn) {
        let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnly {
            button: Some(btn),
            channel: "Mouse",
            raw_code: RawCodeLabel::Static(raw_code),
            is_target: true,
            applied_action: if paused {
                "Paused (Passthrough)"
            } else {
                "Passthrough"
            },
        });
    }
}

fn extract_consumer_usages(
    hidp_fn: Option<HidPGetUsagesExFn>,
    preparsed: Option<&[u8]>,
    report: &[u8],
    usage_buf: &mut Vec<UsageAndPage>,
) -> Vec<u16> {
    if let (Some(f), Some(pp)) = (hidp_fn, preparsed) {
        if usage_buf.len() < 16 {
            usage_buf.resize(16, UsageAndPage::default());
        }
        let mut count: u32 = usage_buf.len() as u32;
        let mut st = unsafe {
            f(
                HIDP_INPUT,
                0,
                usage_buf.as_mut_ptr(),
                &mut count,
                pp.as_ptr(),
                report.as_ptr(),
                report.len() as u32,
            )
        };
        if st == HIDP_STATUS_BUFFER_TOO_SMALL && count > 0 && count <= 128 {
            usage_buf.resize(count as usize, UsageAndPage::default());
            st = unsafe {
                f(
                    HIDP_INPUT,
                    0,
                    usage_buf.as_mut_ptr(),
                    &mut count,
                    pp.as_ptr(),
                    report.as_ptr(),
                    report.len() as u32,
                )
            };
        }
        if st == HIDP_STATUS_SUCCESS {
            let mut out = Vec::new();
            for item in &usage_buf[..(count as usize).min(usage_buf.len())] {
                if item.usage_page == 0x0C && item.usage != 0 && !out.contains(&item.usage) {
                    out.push(item.usage);
                }
            }
            return out;
        }
    }

    parse_consumer_report(report).unwrap_or_default()
}

fn format_hex_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect::<Vec<_>>()
        .join(" ")
}
