//! 전용 Raw Input 스레드 (`HWND_MESSAGE` + `RegisterRawInputDevices` with `RIDEV_INPUTSINK`).
//!
//! - Keyboard (0x01/0x06), Mouse (0x01/0x02), Consumer Control (0x0C/0x01) 구독
//! - `hDevice`별 대상 장치 여부 및 Preparsed Data 캐시
//! - 미번역 Consumer(마이크 0x00CF, OK 0x0041)는 훅 없이 직접 Action Worker로 디스패치
//! - 번역 Consumer(0x0224, 0x0223, 0x00CD, 0x00E2, 0x00E9, 0x00EA) 및 키보드/마우스는 Correlator에 푸시

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::thread;

use crate::actions::WorkerMsg;
use crate::buttons::{
    consumer_usage_to_button, consumer_usage_to_translated_vk, vk_to_button, ButtonId,
};
use crate::correlator::{CorrKey, HookMouseButton};
use crate::device_match::{extract_vid_pid_from_path, matches_target, VidPid};
use crate::hid_parser::{parse_consumer_report, ConsumerStateTracker};
use crate::state::AppState;
use crate::win32::{
    self, GetMessageW, GetRawInputData, PostThreadMessageW, RegisterClassExW,
    RegisterRawInputDevices, DefWindowProcW, DestroyWindow, GetModuleHandleW, HidPGetUsagesExFn,
    Msg, RawInputDevice, RawInputHeader, RawKeyboard, RawMouse, UsageAndPage, WndClassExW,
    GIDC_ARRIVAL, GIDC_REMOVAL, HANDLE, HIDP_INPUT, HIDP_STATUS_BUFFER_TOO_SMALL,
    HIDP_STATUS_SUCCESS, HWND, HWND_MESSAGE, LPARAM, LRESULT, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK,
    RID_INPUT, RIM_TYPEHID, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE, RI_KEY_BREAK,
    RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP, RI_MOUSE_RIGHT_BUTTON_DOWN,
    RI_MOUSE_RIGHT_BUTTON_UP, WM_DESTROY, WM_INPUT, WM_INPUT_DEVICE_CHANGE, WM_QUIT, WPARAM,
};

struct CachedDevice {
    is_target: bool,
    preparsed: Option<Vec<u8>>,
    generation: u64,
}

struct RawContext {
    state: Arc<AppState>,
    hidp_fn: Option<HidPGetUsagesExFn>,
    device_cache: HashMap<usize, CachedDevice>,
    consumer_tracker: ConsumerStateTracker,
    raw_buf: Vec<u8>,
}

static RAW_CTX: OnceLock<std::sync::Mutex<Option<RawContext>>> = OnceLock::new();

fn ctx_slot() -> &'static std::sync::Mutex<Option<RawContext>> {
    RAW_CTX.get_or_init(|| std::sync::Mutex::new(None))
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
            {
                let mut slot = ctx_slot().lock().unwrap();
                *slot = Some(RawContext {
                    state: Arc::clone(&state),
                    hidp_fn,
                    device_cache: HashMap::new(),
                    consumer_tracker: ConsumerStateTracker::default(),
                    raw_buf: vec![0u8; 256],
                });
            }

            let hwnd = match create_message_window() {
                Ok(h) => h,
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };

            if let Err(e) = register_raw_devices(hwnd) {
                unsafe {
                    DestroyWindow(hwnd);
                }
                let _ = ready_tx.send(Err(e));
                return;
            }

            let _ = ready_tx.send(Ok(tid));

            let mut msg = Msg::default();
            unsafe {
                while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                    win32::TranslateMessage(&msg);
                    win32::DispatchMessageW(&msg);
                }
                DestroyWindow(hwnd);
            }

            let mut slot = ctx_slot().lock().unwrap();
            *slot = None;
        })
        .map_err(|e| format!("Raw Input 스레드 생성 실패: {}", e))?;

    let tid = ready_rx
        .recv()
        .map_err(|_| "Raw Input 스레드 초기화 응답 대기 실패".to_string())??;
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
            Err("HWND_MESSAGE Raw Input 윈도우 생성 실패".to_string())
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
            "RegisterRawInputDevices 실패 (오류 {})",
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
            if let Ok(mut guard) = ctx_slot().lock() {
                if let Some(ctx) = guard.as_mut() {
                    handle_wm_input(ctx, l_param as HANDLE);
                }
            }
            0
        }
        WM_INPUT_DEVICE_CHANGE => {
            if let Ok(mut guard) = ctx_slot().lock() {
                if let Some(ctx) = guard.as_mut() {
                    let hdev = l_param as usize;
                    ctx.device_cache.remove(&hdev);
                    ctx.consumer_tracker.clear_device(hdev);
                    if w_param == GIDC_ARRIVAL || w_param == GIDC_REMOVAL {
                        ctx.state.refresh_devices();
                    }
                }
            }
            0
        }
        WM_DESTROY => 0,
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

fn ensure_device_cached<'a>(ctx: &'a mut RawContext, h_device: HANDLE) -> &'a CachedDevice {
    let key = h_device as usize;
    let cur_gen = ctx.state.device_cache_generation.load(Ordering::Acquire);
    let needs_refresh = match ctx.device_cache.get(&key) {
        Some(c) => c.generation != cur_gen,
        None => true,
    };

    if needs_refresh {
        let targets = ctx.state.target_vid_pids.read().unwrap().clone();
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

        ctx.device_cache.insert(
            key,
            CachedDevice {
                is_target,
                preparsed,
                generation: cur_gen,
            },
        );
    }

    ctx.device_cache.get(&key).unwrap()
}

fn handle_wm_input(ctx: &mut RawContext, h_raw_input: HANDLE) {
    let mut size: u32 = 0;
    let hdr_size = std::mem::size_of::<RawInputHeader>() as u32;
    let res = unsafe {
        GetRawInputData(
            h_raw_input,
            RID_INPUT,
            ptr::null_mut(),
            &mut size,
            hdr_size,
        )
    };
    if res == u32::MAX || size < hdr_size {
        return;
    }
    if ctx.raw_buf.len() < size as usize {
        ctx.raw_buf.resize(size as usize, 0);
    }
    let copied = unsafe {
        GetRawInputData(
            h_raw_input,
            RID_INPUT,
            ctx.raw_buf.as_mut_ptr() as *mut c_void,
            &mut size,
            hdr_size,
        )
    };
    if copied == u32::MAX || (copied as usize) < std::mem::size_of::<RawInputHeader>() {
        return;
    }

    let hdr = unsafe { *(ctx.raw_buf.as_ptr() as *const RawInputHeader) };
    // 자체 SendInput 주입 등은 h_device가 NULL이므로 제외 (또는 비대상 처리)
    let is_target = if hdr.h_device.is_null() {
        false
    } else {
        ensure_device_cached(ctx, hdr.h_device).is_target
    };

    let payload_offset = std::mem::size_of::<RawInputHeader>();

    match hdr.dw_type {
        RIM_TYPEKEYBOARD => {
            if (copied as usize) < payload_offset + std::mem::size_of::<RawKeyboard>() {
                return;
            }
            let kb = unsafe { *(ctx.raw_buf[payload_offset..].as_ptr() as *const RawKeyboard) };
            let vk = kb.v_key;
            if vk == 0 || vk == 0xFF {
                return;
            }
            let is_up = (kb.flags & RI_KEY_BREAK) != 0;
            let corr_key = if is_up {
                CorrKey::KeyUp(vk)
            } else {
                CorrKey::KeyDown(vk)
            };
            ctx.state.correlator.push_raw_event(corr_key, is_target);

            if is_target && !is_up {
                if let Some(btn) = vk_to_button(vk) {
                    if ctx.state.is_learn_mode() {
                        ctx.state.record_detected_button(btn);
                    }
                    // 원본 유지이거나 일시 정지 중이면 Raw Input 단계에서 모니터 로그 기록
                    let mapped = ctx.state.get_mapped_action(btn);
                    if mapped.is_none() || ctx.state.is_paused() {
                        let applied = if ctx.state.is_paused() {
                            "일시 정지 (원본 통과)".to_string()
                        } else {
                            "원본 유지".to_string()
                        };
                        let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnly {
                            button: Some(btn),
                            channel: "Keyboard".to_string(),
                            raw_code: format!("VK 0x{:02X}", vk),
                            is_target: true,
                            applied_action: applied,
                        });
                    }
                } else {
                    let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnly {
                        button: None,
                        channel: "Keyboard".to_string(),
                        raw_code: format!("VK 0x{:02X} (미등록 키)", vk),
                        is_target: true,
                        applied_action: "원본 유지".to_string(),
                    });
                }
            }
        }
        RIM_TYPEMOUSE => {
            if (copied as usize) < payload_offset + std::mem::size_of::<RawMouse>() {
                return;
            }
            let ms = unsafe { *(ctx.raw_buf[payload_offset..].as_ptr() as *const RawMouse) };
            let flags = ms.us_button_flags;
            if flags == 0 {
                // 마우스 이동(WM_MOUSEMOVE)은 무시해 성능과 로그를 깨끗하게 유지
                return;
            }

            if (flags & RI_MOUSE_LEFT_BUTTON_DOWN) != 0 {
                ctx.state
                    .correlator
                    .push_raw_event(CorrKey::MouseDown(HookMouseButton::Left), is_target);
                if is_target {
                    handle_target_mouse_down(ctx, ButtonId::MouseLeft, "Left Down");
                }
            }
            if (flags & RI_MOUSE_LEFT_BUTTON_UP) != 0 {
                ctx.state
                    .correlator
                    .push_raw_event(CorrKey::MouseUp(HookMouseButton::Left), is_target);
            }
            if (flags & RI_MOUSE_RIGHT_BUTTON_DOWN) != 0 {
                ctx.state
                    .correlator
                    .push_raw_event(CorrKey::MouseDown(HookMouseButton::Right), is_target);
                if is_target {
                    handle_target_mouse_down(ctx, ButtonId::MouseRight, "Right Down");
                }
            }
            if (flags & RI_MOUSE_RIGHT_BUTTON_UP) != 0 {
                ctx.state
                    .correlator
                    .push_raw_event(CorrKey::MouseUp(HookMouseButton::Right), is_target);
            }
        }
        RIM_TYPEHID => {
            // RAWHID: dwSizeHid (4), dwCount (4), bRawData...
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

            let hidp_fn = ctx.hidp_fn;
            let preparsed = ctx
                .device_cache
                .get(&(hdr.h_device as usize))
                .and_then(|c| c.preparsed.clone());

            for idx in 0..dw_count {
                let s = data_start + idx * dw_size_hid;
                let e = s + dw_size_hid;
                let report = ctx.raw_buf[s..e].to_vec();
                let usages = extract_consumer_usages(hidp_fn, preparsed.as_deref(), &report);
                let raw_hex = format_hex_bytes(&report);
                let transition = ctx
                    .consumer_tracker
                    .update(hdr.h_device as usize, &usages);

                for rel in transition.released {
                    if let Some(vk) = consumer_usage_to_translated_vk(rel) {
                        if is_target {
                            ctx.state.correlator.set_target_consumer_held(vk, false);
                        }
                        ctx.state
                            .correlator
                            .push_raw_event(CorrKey::KeyUp(vk), is_target);
                    }
                }

                for prs in transition.pressed {
                    if let Some(vk) = consumer_usage_to_translated_vk(prs) {
                        if is_target {
                            ctx.state.correlator.set_target_consumer_held(vk, true);
                        }
                        ctx.state
                            .correlator
                            .push_raw_event(CorrKey::KeyDown(vk), is_target);
                    }

                    if !is_target {
                        continue;
                    }

                    if let Some(btn) = consumer_usage_to_button(prs) {
                        if ctx.state.is_learn_mode() {
                            ctx.state.record_detected_button(btn);
                        }
                        let paused = ctx.state.is_paused();
                        let recording = ctx.state.is_recording();

                        if consumer_usage_to_translated_vk(prs).is_none() {
                            // Windows 미번역 Consumer (마이크 0x00CF / 0x0221, OK 자이로 OFF 0x0041)
                            // -> 훅 없이 직접 Action Worker로 디스패치 (단, 원본 유지면 아무 것도 주입하지 않음)
                            if paused || recording {
                                let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnly {
                                    button: Some(btn),
                                    channel: "Consumer (미번역)".to_string(),
                                    raw_code: format!("0x{:04X} [{}]", prs, raw_hex),
                                    is_target: true,
                                    applied_action: if paused {
                                        "일시 정지 (무시)".to_string()
                                    } else {
                                        "단축키 녹화 중 (무시)".to_string()
                                    },
                                });
                            } else if let Some(action) = ctx.state.get_mapped_action(btn) {
                                let _ = ctx.state.worker_tx.send(WorkerMsg::ExecuteAndLog {
                                    button: btn,
                                    channel: "Consumer (미번역)".to_string(),
                                    raw_code: format!("0x{:04X} [{}]", prs, raw_hex),
                                    action,
                                });
                            } else {
                                let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnly {
                                    button: Some(btn),
                                    channel: "Consumer (미번역)".to_string(),
                                    raw_code: format!("0x{:04X} [{}]", prs, raw_hex),
                                    is_target: true,
                                    applied_action: "원본 유지".to_string(),
                                });
                            }
                        } else {
                            // Windows 번역 Consumer (0x0224, 0x0223, 0x00CD, 0x00E2, 0x00E9, 0x00EA)
                            // 원본 유지이거나 일시 정지면 여기서 로그 기록
                            if ctx.state.get_mapped_action(btn).is_none() || paused {
                                let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnly {
                                    button: Some(btn),
                                    channel: "Consumer (VK)".to_string(),
                                    raw_code: format!("0x{:04X} [{}]", prs, raw_hex),
                                    is_target: true,
                                    applied_action: if paused {
                                        "일시 정지 (원본 통과)".to_string()
                                    } else {
                                        "원본 유지".to_string()
                                    },
                                });
                            }
                        }
                    } else {
                        let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnly {
                            button: None,
                            channel: "Consumer".to_string(),
                            raw_code: format!("0x{:04X} [{}]", prs, raw_hex),
                            is_target: true,
                            applied_action: "원본 유지".to_string(),
                        });
                    }
                }
            }
        }
        _ => {}
    }
}

fn handle_target_mouse_down(ctx: &RawContext, btn: ButtonId, raw_code: &str) {
    if ctx.state.is_learn_mode() {
        ctx.state.record_detected_button(btn);
    }
    if ctx.state.get_mapped_action(btn).is_none() || ctx.state.is_paused() {
        let _ = ctx.state.worker_tx.send(WorkerMsg::LogOnly {
            button: Some(btn),
            channel: "Mouse".to_string(),
            raw_code: raw_code.to_string(),
            is_target: true,
            applied_action: if ctx.state.is_paused() {
                "일시 정지 (원본 통과)".to_string()
            } else {
                "원본 유지".to_string()
            },
        });
    }
}

fn extract_consumer_usages(
    hidp_fn: Option<HidPGetUsagesExFn>,
    preparsed: Option<&[u8]>,
    report: &[u8],
) -> Vec<u16> {
    if let (Some(f), Some(pp)) = (hidp_fn, preparsed) {
        let mut count: u32 = 16;
        let mut list = vec![UsageAndPage::default(); count as usize];
        let mut st = unsafe {
            f(
                HIDP_INPUT,
                0,
                list.as_mut_ptr(),
                &mut count,
                pp.as_ptr(),
                report.as_ptr(),
                report.len() as u32,
            )
        };
        if st == HIDP_STATUS_BUFFER_TOO_SMALL && count > 0 && count <= 128 {
            list.resize(count as usize, UsageAndPage::default());
            st = unsafe {
                f(
                    HIDP_INPUT,
                    0,
                    list.as_mut_ptr(),
                    &mut count,
                    pp.as_ptr(),
                    report.as_ptr(),
                    report.len() as u32,
                )
            };
        }
        if st == HIDP_STATUS_SUCCESS {
            let mut out = Vec::new();
            for item in &list[..(count as usize).min(list.len())] {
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
