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
mod i18n;
mod icon_art;
mod json;
mod raw_input;
mod state;
mod tray;
mod trigger_engine;
mod win32;
mod winusb_mi02;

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
    win32::enable_per_monitor_dpi_awareness();
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--install-mi02-winusb") {
        win32::attach_parent_console_if_needed();
        return run_mi02_driver_cli(&args, true);
    }
    if args.iter().any(|a| a == "--restore-mi02-hid") {
        win32::attach_parent_console_if_needed();
        return run_mi02_driver_cli(&args, false);
    }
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
    println!("G10SRemapper — Driverless button remapper for G10S Pro BT 2.4G/BLE remotes");
    println!("Usage:");
    println!("  G10SRemapper.exe                      Start tray app + open settings GUI");
    println!("  G10SRemapper.exe --minimized          Start tray icon only without opening GUI");
    println!("  G10SRemapper.exe --list-devices       Print Raw Input & G10S / MI_02 device status");
    println!("  G10SRemapper.exe --self-test          Run config, HTTP server, auth & i18n self-test");
    println!("  G10SRemapper.exe --install-mi02-winusb  (Admin) Isolate MI_02 keyboard onto inbox WinUSB");
    println!("  G10SRemapper.exe --restore-mi02-hid     (Admin) Restore MI_02 keyboard to default HidUsb");
}

fn parse_mi02_result_file_arg(args: &[String]) -> Option<std::path::PathBuf> {
    let mut i = 0;
    while i + 1 < args.len() {
        if args[i] == "--mi02-result-file" {
            return Some(std::path::PathBuf::from(&args[i + 1]));
        }
        i += 1;
    }
    None
}

fn run_mi02_driver_cli(args: &[String], install_winusb: bool) -> ExitCode {
    let cfg_path = win32::appdata_config_path();
    let (cfg, _warn) = Config::load_or_default(&cfg_path).unwrap_or_else(|_| (Config::default(), None));
    let targets = cfg.target_vid_pids();
    let res = if install_winusb {
        winusb_mi02::install_mi02_winusb(&targets)
    } else {
        winusb_mi02::restore_mi02_hid(&targets)
    };
    let result_file = parse_mi02_result_file_arg(args);
    match res {
        Ok(msg) => {
            if let Some(path) = result_file {
                let _ = std::fs::write(path, &msg);
            }
            println!("{}", msg);
            ExitCode::SUCCESS
        }
        Err(err) => {
            if let Some(path) = result_file {
                let _ = std::fs::write(path, &err);
            }
            eprintln!("[ERROR] {}", err);
            ExitCode::FAILURE
        }
    }
}

fn run_list_devices() -> ExitCode {
    let cfg_path = win32::appdata_config_path();
    let (cfg, warn) = match Config::load_or_default(&cfg_path) {
        Ok(res) => res,
        Err(e) => {
            eprintln!("[WARN] Failed to load config (using defaults): {}", e);
            (Config::default(), None)
        }
    };
    if let Some(w) = warn {
        eprintln!("[WARN] {}", w);
    }

    let targets = cfg.target_vid_pids();
    let target_list_str: Vec<String> = targets.iter().map(|v| v.format_usb()).collect();
    println!("=== G10SRemapper Device Enumeration Diagnostics ===");
    println!("Target VID/PIDs: {}", target_list_str.join(", "));

    let devices = enumerate_raw_input_devices(&targets);
    let target_devs: Vec<_> = devices.iter().filter(|d| d.is_target).collect();

    println!(
        "Total Raw Input devices: {} | Matched targets: {}",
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

    let mi02_nodes = winusb_mi02::find_target_mi02_usb_nodes(&targets);
    let mi02_winusb_paths = winusb_mi02::find_mi02_winusb_device_paths(&targets);
    println!();
    println!("=== MI_02 Keyboard Interface Isolation Status (Read-Only) ===");
    if mi02_nodes.is_empty() {
        println!("No target USB MI_02 nodes detected");
    } else {
        for n in &mi02_nodes {
            println!(
                "  - {} ({}) | service={} | WinUSB GUIDs={}",
                n.instance_id,
                n.vid_pid.format_colon(),
                if n.service.is_empty() { "-" } else { &n.service },
                n.interface_guids.len()
            );
        }
        println!("Direct WinUSB accessible paths: {}", mi02_winusb_paths.len());
    }

    ExitCode::SUCCESS
}

fn run_self_test() -> ExitCode {
    println!("=== G10SRemapper Self-Test (--self-test) ===");

    // 1. Default config check (100% passthrough, language 'en', advanced_mode false)
    let default_cfg = Config::default();
    if !default_cfg.active_mappings_map().is_empty()
        || !default_cfg.active_triggers_map().is_empty()
        || default_cfg.double_press_ms != 280
        || default_cfg.long_press_ms != 450
        || default_cfg.language != "en"
        || default_cfg.active_profile != "Default"
        || default_cfg.advanced_mode
    {
        eprintln!("[FAIL] Initial default config check failed (expected 0 mappings, timing 280/450ms, language 'en', profile 'Default', advanced_mode false).");
        return ExitCode::FAILURE;
    }
    println!(
        "[1/5] Default config check passed (active_profile: '{}', language: '{}', timing: {}/{}ms, 0 mappings)",
        default_cfg.active_profile,
        default_cfg.language,
        default_cfg.double_press_ms,
        default_cfg.long_press_ms
    );

    // 2. Temp state + Action Worker + HTTP server startup (without touching disk config)
    let token = win32::random_hex_token(32);
    let (tx, rx) = mpsc::channel();
    let state = Arc::new(AppState::new(default_cfg, None, token.clone(), tx));
    let worker_handle = spawn_action_worker(Arc::clone(&state), rx);

    let srv = match start_http_server(Arc::clone(&state)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[FAIL] Built-in HTTP server start failed: {}", e);
            let _ = state.worker_tx.send(WorkerMsg::Shutdown);
            let _ = worker_handle.join();
            return ExitCode::FAILURE;
        }
    };
    let port = srv.port;
    println!("[2/5] Built-in HTTP server started (127.0.0.1:{})", port);

    // 3. Unauthenticated 401 rejection + authenticated 200 verification
    let unauth_code = match loopback_http_call(port, "GET", "/api/status", None, None) {
        Ok((c, _)) => c,
        Err(e) => {
            eprintln!("[FAIL] Unauthenticated HTTP call failed: {}", e);
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    };
    if unauth_code != 401 {
        eprintln!("[FAIL] Unauthenticated request did not return 401: {}", unauth_code);
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }

    let (status_code, status_body) =
        match loopback_http_call(port, "GET", "/api/status", Some(&token), None) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[FAIL] Authenticated /api/status call failed: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    if status_code != 200 {
        eprintln!("[FAIL] /api/status returned non-200 status: {}", status_code);
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    let parsed = match parse_json(&status_body) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[FAIL] Failed to parse /api/status JSON: {}", e);
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    };
    let status_lang = parsed
        .get("language")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let langs_arr = parsed.get("supported_languages").and_then(|v| v.as_array());
    let has_langs = langs_arr
        .map(|a| {
            a.len() == i18n::SUPPORTED_LANGUAGES.len()
                && a.first()
                    .and_then(|item| item.get("code"))
                    .and_then(|c| c.as_str())
                    == Some("en")
        })
        .unwrap_or(false);
    let has_mi02_fields = parsed.get("mi02_winusb_active").and_then(|v| v.as_bool()).is_some()
        && parsed
            .get("mi02_isolation_state")
            .and_then(|v| v.as_str())
            .is_some();
    let has_adv_false = parsed.get("advanced_mode").and_then(|v| v.as_bool()) == Some(false);
    if status_lang != "en" || !has_langs || !has_mi02_fields || !has_adv_false {
        eprintln!("[FAIL] /api/status validation failed for default language ('en'), advanced_mode (false), supported_languages, or mi02 fields");
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    let (loc_unauth, _) = match loopback_http_call(port, "GET", "/api/locale?lang=en", None, None) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[FAIL] Unauthenticated /api/locale call failed: {}", e);
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    };
    let (loc_bad, _) =
        match loopback_http_call(port, "GET", "/api/locale?lang=jp", Some(&token), None) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[FAIL] Invalid /api/locale call failed: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    let (loc_ok, loc_body) =
        match loopback_http_call(port, "GET", "/api/locale?lang=ja", Some(&token), None) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[FAIL] /api/locale?lang=ja call failed: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    if loc_unauth != 401 || loc_bad != 400 || loc_ok != 200 || !loc_body.contains("\"ja\"") {
        eprintln!(
            "[FAIL] /api/locale validation failed (unauth={}, bad={}, ok={})",
            loc_unauth, loc_bad, loc_ok
        );
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    let (mi02_unauth1, _) =
        match loopback_http_call(port, "POST", "/api/mi02/install_winusb", None, Some("{}")) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[FAIL] Unauthenticated /api/mi02/install_winusb call failed: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    let (mi02_unauth2, _) =
        match loopback_http_call(port, "POST", "/api/mi02/restore_hid", None, Some("{}")) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[FAIL] Unauthenticated /api/mi02/restore_hid call failed: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    if mi02_unauth1 != 401 || mi02_unauth2 != 401 {
        eprintln!(
            "[FAIL] /api/mi02/* unauthenticated blocking failed ({}, {})",
            mi02_unauth1, mi02_unauth2
        );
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
        "[3/5] Session auth & /api/status passed (401 guard OK, target devices {} / total {})",
        target_cnt, total_cnt
    );

    // 4. HTML SSR root + /api/devices + icon assets verification
    let (html_code, html_body) =
        match loopback_http_call(port, "GET", &format!("/?t={}", token), None, None) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[FAIL] GET / failed: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    if html_code != 200
        || !html_body.contains("<html lang=\"en\">")
        || !html_body.contains("const INITIAL_LANG = \"en\";")
        || !html_body.contains("G10S Remapper — ")
        || html_body.contains("__G10S_TOKEN__")
        || html_body.contains("__G10S_INITIAL_LOCALE__")
        || html_body.contains("__G10S_EN_LOCALE__")
        || html_body.contains("__G10S_SUPPORTED_LANGS__")
        || html_body.contains("__G10S_INITIAL_LANG__")
        || html_body.contains("__G10S_INITIAL_ADVANCED__")
        || html_body.contains("__G10S_BODY_CLASS__")
        || html_body.contains("__G10S_HTML_LANG__")
        || html_body.contains("__G10S_DOC_TITLE__")
    {
        eprintln!("[FAIL] Embedded SSR HTML token substitution validation failed");
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    let (img_unauth, _) =
        match loopback_http_call(port, "GET", "/assets/g10s-pro-bt.png", None, None) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[FAIL] Unauthenticated image asset call failed: {}", e);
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
            eprintln!("[FAIL] Authenticated image asset call failed: {}", e);
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    };
    if img_unauth != 401 || img_ok != 200 {
        eprintln!(
            "[FAIL] /assets/g10s-pro-bt.png auth validation failed (unauth={}, auth={})",
            img_unauth, img_ok
        );
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    for asset_path in [
        "/assets/app-icon-256.png",
        "/assets/app-icon-64.png",
        "/assets/app-icon.ico",
    ] {
        let (unauth_c, _) = match loopback_http_call(port, "GET", asset_path, None, None) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[FAIL] Unauthenticated {} call failed: {}", asset_path, e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
        let (auth_c, auth_b) = match loopback_http_call(
            port,
            "GET",
            &format!("{}?t={}", asset_path, token),
            None,
            None,
        ) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[FAIL] Authenticated {} call failed: {}", asset_path, e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
        if unauth_c != 401 || auth_c != 200 || auth_b.len() < 16 {
            eprintln!(
                "[FAIL] {} auth/byte validation failed (unauth={}, auth={}, len={})",
                asset_path,
                unauth_c,
                auth_c,
                auth_b.len()
            );
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    }
    if let Some(exe_path) = win32::current_exe_path() {
        let (icon_cnt, icon_valid) = win32::count_embedded_exe_icons(&exe_path);
        if icon_cnt == 0 || !icon_valid {
            eprintln!(
                "[FAIL] Failed to extract embedded EXE icon resource (RT_GROUP_ICON) from {} (cnt={}, valid={})",
                exe_path.display(),
                icon_cnt,
                icon_valid
            );
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    }
    let (dev_code, _) = match loopback_http_call(port, "GET", "/api/devices", Some(&token), None) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[FAIL] /api/devices call failed: {}", e);
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    };
    if dev_code != 200 {
        eprintln!("[FAIL] /api/devices returned non-200 status: {}", dev_code);
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    println!("[4/5] Embedded UI HTML, icon assets & /api/devices passed");

    // 5. Add mappings -> activate hook_mask -> switch language ('ko') preserving mappings -> revert passthrough -> clear hook_mask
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
                eprintln!("[FAIL] /api/config mapping apply failed: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    if post_code != 200
        || !state.hook_mask.contains_vk(0x08)
        || !state.hook_mask.contains_vk(0x2E)
        || !state.hook_mask.contains_vk(0x5D)
    {
        eprintln!("[FAIL] hook_mask did not activate after applying mappings");
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }

    mapped_cfg.language = "ko".to_string();
    let ko_json = mapped_cfg.to_json_pretty();
    let (ko_code, _) =
        match loopback_http_call(port, "POST", "/api/config", Some(&token), Some(&ko_json)) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[FAIL] /api/config language switch to 'ko' failed: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    let (ko_st_code, ko_st_body) =
        match loopback_http_call(port, "GET", "/api/status", Some(&token), None) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[FAIL] /api/status re-query failed: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    let ko_lang_ok = parse_json(&ko_st_body)
        .ok()
        .and_then(|v| v.get("language").and_then(|l| l.as_str()).map(|s| s == "ko"))
        .unwrap_or(false);
    if ko_code != 200 || ko_st_code != 200 || !ko_lang_ok || !state.hook_mask.contains_vk(0x2E) {
        eprintln!("[FAIL] Language switch ('ko') and mapping preservation check failed");
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }

    let revert_json = Config::default().to_json_pretty();
    let (rev_code, _) =
        match loopback_http_call(port, "POST", "/api/config", Some(&token), Some(&revert_json)) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[FAIL] /api/config revert to passthrough failed: {}", e);
                cleanup_self_test(&state, srv, worker_handle);
                return ExitCode::FAILURE;
            }
        };
    if rev_code != 200
        || state.hook_mask.contains_vk(0x08)
        || state.hook_mask.contains_vk(0x2E)
        || state.hook_mask.contains_vk(0x5D)
    {
        eprintln!("[FAIL] hook_mask did not clear after reverting to passthrough");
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
            eprintln!("[FAIL] /api/events call failed: {}", e);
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
            eprintln!("[FAIL] /api/test_action call failed: {}", e);
            cleanup_self_test(&state, srv, worker_handle);
            return ExitCode::FAILURE;
        }
    };
    if ev_code != 200 || test_code != 200 {
        eprintln!("[FAIL] /api/events ({}) or /api/test_action ({}) failed", ev_code, test_code);
        cleanup_self_test(&state, srv, worker_handle);
        return ExitCode::FAILURE;
    }
    println!("[5/5] Live hot-reload, language switch, passthrough revert & long-poll API passed");

    cleanup_self_test(&state, srv, worker_handle);
    println!("All self-tests passed.");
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

    let winusb_handle = winusb_mi02::spawn_winusb_mi02_thread(Arc::clone(&state));

    let tray_res = tray::run_tray_loop(Arc::clone(&state), !minimized);

    state.shutdown.store(true, Ordering::Release);
    winusb_handle.stop();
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
