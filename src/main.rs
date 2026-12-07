//! G10SRemapper 진입점 (Windows 트레이 앱 + 한국어 웹 GUI + CLI 진단 플래그).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod buttons;
mod config;
mod correlator;
mod device_match;
mod hid_parser;
mod hook_engine;
mod http_server;
mod json;
mod raw_input;
mod state;
mod tray;
mod trigger_engine;
mod win32;

use std::process::ExitCode;
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc};

use crate::actions::{spawn_action_worker, Action, WorkerMsg};
use crate::buttons::ButtonId;
use crate::config::Config;
use crate::device_match::enumerate_raw_input_devices;
use crate::http_server::{loopback_http_call, start_http_server};
use crate::json::parse_json;
use crate::state::AppState;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--list-devices") {
        win32::attach_parent_console_if_needed();
        return run_list_devices();
    }
    if args.iter().any(|a| a == "--self-test") {
        win32::attach_parent_console_if_needed();
        return run_self_test();
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        win32::attach_parent_console_if_needed();
        print_help();
        return ExitCode::SUCCESS;
    }

    let minimized = args.iter().any(|a| a == "--minimized");
    run_tray_app(minimized)
}

fn print_help() {
    println!("G10SRemapper — G10S Pro BT 2.4G 무드라이버 버튼 리매퍼");
    println!("사용법:");
    println!("  G10SRemapper.exe               트레이 앱 실행 + 설정 GUI 창 열기");
    println!("  G10SRemapper.exe --minimized   설정 창 없이 트레이 아이콘만 시작");
    println!("  G10SRemapper.exe --list-devices 연결된 Raw Input 및 G10S 장치 목록 출력");
    println!("  G10SRemapper.exe --self-test   설정/내장 서버/토큰 인증/핫리로드 자가 진단");
}

fn run_list_devices() -> ExitCode {
    let cfg_path = win32::appdata_config_path();
    let (cfg, warn) = match Config::load_or_default(&cfg_path) {
        Ok(res) => res,
        Err(e) => {
            eprintln!("[경고] 설정 로드 실패(기본 대상 사용): {}", e);
            (Config::default(), None)
        }
    };
    if let Some(w) = warn {
        eprintln!("[경고] {}", w);
    }

    let targets = cfg.target_vid_pids();
    let target_list_str: Vec<String> = targets.iter().map(|v| v.format_usb()).collect();
    println!("=== G10SRemapper 장치 열거 진단 ===");
    println!("설정 대상 VID/PID: {}", target_list_str.join(", "));

    let devices = enumerate_raw_input_devices(&targets);
    let target_devs: Vec<_> = devices.iter().filter(|d| d.is_target).collect();

    println!(
        "전체 Raw Input 장치: {}개 | 대상 일치 장치: {}개",
        devices.len(),
        target_devs.len()
    );
    println!();

    for (idx, d) in devices.iter().enumerate() {
        let mark = if d.is_target { "[TARGET]" } else { "[OTHER] " };
        let vp = d
            .vid_pid
            .map(|x| x.format_colon())
            .unwrap_or_else(|| "----:----".to_string());
        let usage = match (d.usage_page, d.usage) {
            (Some(up), Some(u)) => format!("0x{:02X}/0x{:02X}", up, u),
            _ => "-".to_string(),
        };
        println!(
            "{:02}. {} {:<8} {:<3} {:<9} {:<12} usage={:<11} {}",
            idx + 1,
            mark,
            d.device_type,
            d.transport,
            vp,
            d.interface_hint,
            usage,
            d.path
        );
    }

    ExitCode::SUCCESS
}

fn run_self_test() -> ExitCode {
    println!("=== G10SRemapper 자가 진단 (--self-test) ===");

    // 1. 기본 설정 검증 (100% 원본 유지 확인)
    let default_cfg = Config::default();
    if !default_cfg.active_mappings_map().is_empty()
        || !default_cfg.active_triggers_map().is_empty()
        || default_cfg.double_press_ms != 280
        || default_cfg.long_press_ms != 450
        || default_cfg.language != "ko"
    {
        eprintln!("[실패] 초기 기본 설정 검증 오류(매핑 0개, 기본 타이밍 280/450ms 및 기본 언어 'ko' 필요).");
        return ExitCode::FAILURE;
    }
    println!("[1/5] 기본 설정 로드 검증 통과 (활성 프로필: '{}', 언어: '{}', 타이밍: {}/{}ms, 초기 매핑 0개)", default_cfg.active_profile, default_cfg.language, default_cfg.double_press_ms, default_cfg.long_press_ms);

    // 2. 임시 상태 + Action Worker + HTTP 서버 기동 (디스크 설정 파일 미오염)
    let token = win32::random_hex_token(32);
    let (tx, rx) = mpsc::channel();
    let state = Arc::new(AppState::new(default_cfg, None, token.clone(), tx));
    let worker_handle = spawn_action_worker(Arc::clone(&state), rx);

    let srv = match start_http_server(Arc::clone(&state)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[실패] 내장 HTTP 서버 기동 오류: {}", e);
            let _ = state.worker_tx.send(WorkerMsg::Shutdown);
            let _ = worker_handle.join();
            return ExitCode::FAILURE;
        }
    };
    let port = srv.port;
    println!("[2/5] 내장 HTTP 서버 기동 통과 (127.0.0.1:{})", port);

    // 3. 미인증 401 거부 + 토큰 인증 200 검증
    let unauth_code = match loopback_http_call(port, "GET", "/api/status", None, None) {
        Ok((c, _)) => c,
        Err(e) => {
            eprintln!("[실패] 미인증 HTTP 호출 실패: {}", e);
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    };
    if unauth_code != 401 {
        eprintln!("[실패] 미인증 요청 상태 코드가 401이 아님: {}", unauth_code);
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }

    let (status_code, status_body) =
        match loopback_http_call(port, "GET", "/api/status", Some(&token), None) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[실패] 토큰 인증 /api/status 호출 실패: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    if status_code != 200 {
        eprintln!("[실패] /api/status 응답 오류: {}", status_code);
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    let parsed = match parse_json(&status_body) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[실패] /api/status JSON 파싱 실패: {}", e);
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    };
    let status_lang = parsed
        .get("language")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if status_lang != "ko" {
        eprintln!("[실패] /api/status 초기 language가 'ko'가 아님: '{}'", status_lang);
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    let target_cnt = parsed
        .get("target_device_count")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let total_cnt = parsed
        .get("total_device_count")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    println!(
        "[3/5] 토큰 인증 & /api/status 검증 통과 (401 차단 확인, 감지된 대상 장치 {} / 전체 {})",
        target_cnt, total_cnt
    );

    // 4. HTML 루트 및 /api/devices, /api/events 검증
    let (html_code, html_body) =
        match loopback_http_call(port, "GET", &format!("/?t={}", token), None, None) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[실패] GET / 호출 실패: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    if html_code != 200 || !html_body.contains("G10S Remapper") || html_body.contains("__G10S_TOKEN__") {
        eprintln!("[실패] 내장 한국어 UI HTML 토큰 치환 검증 실패");
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    let (img_unauth, _) =
        match loopback_http_call(port, "GET", "/assets/g10s-pro-bt.png", None, None) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[실패] 미인증 이미지 에셋 호출 실패: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    let (img_ok, _) = match loopback_http_call(
        port,
        "GET",
        &format!("/assets/g10s-pro-bt.png?t={}", token),
        None,
        None,
    ) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[실패] 인증 이미지 에셋 호출 실패: {}", e);
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    };
    if img_unauth != 401 || img_ok != 200 {
        eprintln!(
            "[실패] /assets/g10s-pro-bt.png 인증 검증 오류 (unauth={}, auth={})",
            img_unauth, img_ok
        );
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    let (dev_code, _) = match loopback_http_call(port, "GET", "/api/devices", Some(&token), None) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[실패] /api/devices 호출 실패: {}", e);
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    };
    if dev_code != 200 {
        eprintln!("[실패] /api/devices 응답 오류: {}", dev_code);
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    println!("[4/5] 내장 UI HTML 및 /api/devices 검증 통과");

    // 5. 매핑 추가 -> hook_mask 즉시 활성 -> 더블프레스 전용 매핑(single=Passthrough) 활성 -> 언어 전환("en") 매핑 보존 -> 원본 유지 복구 -> hook_mask 즉시 해제 검증
    let mut mapped_cfg = Config::default();
    mapped_cfg
        .active_profile_mut()
        .set_trigger_action(
            ButtonId::KeyDel,
            crate::trigger_engine::TriggerKind::Single,
            Action::Block,
        )
        .unwrap();
    mapped_cfg
        .active_profile_mut()
        .set_trigger_action(
            ButtonId::KeyMenu,
            crate::trigger_engine::TriggerKind::Double,
            Action::Shortcut {
                modifiers: vec![],
                key: "Enter".to_string(),
            },
        )
        .unwrap();
    let mapped_json = mapped_cfg.to_json_pretty();
    let (post_code, _) =
        match loopback_http_call(port, "POST", "/api/config", Some(&token), Some(&mapped_json)) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[실패] /api/config 매핑 적용 실패: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    if post_code != 200
        || !state.hook_mask.contains_vk(0x08)
        || !state.hook_mask.contains_vk(0x2E)
        || !state.hook_mask.contains_vk(0x5D)
    {
        eprintln!("[실패] 매핑 적용 후 hook_mask 반영 오류");
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }

    mapped_cfg.language = "en".to_string();
    let en_json = mapped_cfg.to_json_pretty();
    let (en_code, _) =
        match loopback_http_call(port, "POST", "/api/config", Some(&token), Some(&en_json)) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[실패] /api/config 영어 전환 실패: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    let (en_st_code, en_st_body) =
        match loopback_http_call(port, "GET", "/api/status", Some(&token), None) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[실패] /api/status 재조회 실패: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    let en_lang_ok = parse_json(&en_st_body)
        .ok()
        .and_then(|v| v.get("language").and_then(|l| l.as_str()).map(|s| s == "en"))
        .unwrap_or(false);
    if en_code != 200 || en_st_code != 200 || !en_lang_ok || !state.hook_mask.contains_vk(0x2E) {
        eprintln!("[실패] 언어 전환('en') 및 매핑 보존 검증 실패");
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }

    let revert_json = Config::default().to_json_pretty();
    let (rev_code, _) =
        match loopback_http_call(port, "POST", "/api/config", Some(&token), Some(&revert_json)) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[실패] /api/config 원본 복구 실패: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    if rev_code != 200
        || state.hook_mask.contains_vk(0x08)
        || state.hook_mask.contains_vk(0x2E)
        || state.hook_mask.contains_vk(0x5D)
    {
        eprintln!("[실패] 원본 유지 복구 후 hook_mask 해제 오류");
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }

    let (ev_code, _) = match loopback_http_call(
        port,
        "GET",
        "/api/events?since=0&det_since=0&wait=0",
        Some(&token),
        None,
    ) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[실패] /api/events 호출 실패: {}", e);
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    };
    let (test_code, _) = match loopback_http_call(
        port,
        "POST",
        "/api/test_action",
        Some(&token),
        Some(r#"{"trigger":"double","action":{"type":"passthrough"}}"#),
    ) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[실패] /api/test_action 호출 실패: {}", e);
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    };
    if ev_code != 200 || test_code != 200 {
        eprintln!("[실패] /api/events({}) 또는 /api/test_action({}) 응답 오류", ev_code, test_code);
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    println!("[5/5] 실시간 매핑 추가 → 원본 유지 복구 핫리로드 및 Long-poll API 검증 통과");

    cleanup_self_test(&state, srv, worker_handle);
    println!("모든 자가 진단 통과.");
    ExitCode::SUCCESS
}

fn cleanup_self_test(
    state: &Arc<AppState>,
    srv: http_server::HttpServerHandle,
    worker_handle: std::thread::JoinHandle<()>,
) {
    state.shutdown.store(true, Ordering::Release);
    srv.stop();
    let _ = state.worker_tx.send(WorkerMsg::Shutdown);
    let _ = worker_handle.join();
}

fn run_tray_app(minimized: bool) -> ExitCode {
    let Ok(_guard) = win32::acquire_single_instance_mutex() else {
        if !minimized {
            win32::notify_existing_instance_open_settings();
        }
        return ExitCode::SUCCESS;
    };

    let cfg_path = win32::appdata_config_path();
    let (cfg, _warn) = Config::load_or_default(&cfg_path).unwrap_or_else(|_| (Config::default(), None));
    if !cfg_path.exists() {
        let _ = cfg.save_atomic(&cfg_path);
    }

    let token = win32::random_hex_token(32);
    let (tx, rx) = mpsc::channel();
    let state = Arc::new(AppState::new(cfg, Some(cfg_path), token, tx));

    let worker_handle = spawn_action_worker(Arc::clone(&state), rx);

    let trigger_handle = match trigger_engine::spawn_trigger_timer_thread(Arc::clone(&state)) {
        Ok(h) => h,
        Err(_) => {
            state.shutdown.store(true, Ordering::Release);
            let _ = state.worker_tx.send(WorkerMsg::Shutdown);
            let _ = worker_handle.join();
            return ExitCode::FAILURE;
        }
    };

    let srv = match start_http_server(Arc::clone(&state)) {
        Ok(s) => s,
        Err(_) => {
            state.shutdown.store(true, Ordering::Release);
            trigger_handle.stop();
            let _ = state.worker_tx.send(WorkerMsg::Shutdown);
            let _ = worker_handle.join();
            return ExitCode::FAILURE;
        }
    };

    let raw_handle = match raw_input::spawn_raw_input_thread(Arc::clone(&state)) {
        Ok(h) => h,
        Err(_) => {
            state.shutdown.store(true, Ordering::Release);
            srv.stop();
            trigger_handle.stop();
            let _ = state.worker_tx.send(WorkerMsg::Shutdown);
            let _ = worker_handle.join();
            return ExitCode::FAILURE;
        }
    };

    let hook_handle = match hook_engine::spawn_hook_thread(Arc::clone(&state)) {
        Ok(h) => h,
        Err(_) => {
            state.shutdown.store(true, Ordering::Release);
            raw_handle.stop();
            srv.stop();
            trigger_handle.stop();
            let _ = state.worker_tx.send(WorkerMsg::Shutdown);
            let _ = worker_handle.join();
            return ExitCode::FAILURE;
        }
    };

    let tray_res = tray::run_tray_loop(Arc::clone(&state), !minimized);

    state.shutdown.store(true, Ordering::Release);
    hook_handle.stop();
    raw_handle.stop();
    trigger_handle.stop();
    srv.stop();
    let _ = state.worker_tx.send(WorkerMsg::Shutdown);
    let _ = worker_handle.join();

    if tray_res.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
