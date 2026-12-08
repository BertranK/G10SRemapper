//! Windows 시스템 트레이 아이콘 및 다중언어 우클릭 메뉴 루프.

use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::state::AppState;
use crate::win32::{
    self, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetModuleHandleW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow,
    Shell_NotifyIconW, TrackPopupMenu, TranslateMessage, WndClassExW, HICON, HWND, LPARAM,
    LRESULT, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, Msg, NIF_ICON,
    NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NotifyIconDataW, Point,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY,
    WM_LBUTTONUP, WM_NULL, WM_OPEN_SETTINGS, WM_RBUTTONUP, WPARAM,
};

const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const WM_TRAY_REFRESH: u32 = WM_APP + 2;
const TRAY_ICON_ID: u32 = 1;

const CMD_OPEN_SETTINGS: usize = 1001;
const CMD_TOGGLE_PAUSE: usize = 1002;
const CMD_TOGGLE_AUTOSTART: usize = 1003;
const CMD_EXIT: usize = 1004;
const CMD_PROFILE_BASE: usize = 2000;

struct TrayRuntime {
    state: Arc<AppState>,
    hwnd: usize,
    icon_active: usize,
    icon_paused: usize,
    taskbar_created_msg: u32,
    last_open: Option<Instant>,
}

static TRAY_CTX: OnceLock<std::sync::Mutex<Option<TrayRuntime>>> = OnceLock::new();

fn tray_slot() -> &'static std::sync::Mutex<Option<TrayRuntime>> {
    TRAY_CTX.get_or_init(|| std::sync::Mutex::new(None))
}

const OPEN_DEBOUNCE: Duration = Duration::from_millis(600);

pub fn open_settings_window(state: &AppState) {
    let port = state.port.load(Ordering::Acquire);
    if port == 0 {
        return;
    }
    let url = format!("http://127.0.0.1:{}/?t={}", port, state.auth_token);
    win32::launch_app_window(&url);
}

fn open_settings_debounced() {
    let state_opt = {
        let Ok(mut guard) = tray_slot().lock() else {
            return;
        };
        let Some(rt) = guard.as_mut() else {
            return;
        };
        let now = Instant::now();
        if let Some(prev) = rt.last_open {
            if now.duration_since(prev) < OPEN_DEBOUNCE {
                return;
            }
        }
        rt.last_open = Some(now);
        Some(Arc::clone(&rt.state))
    };
    if let Some(st) = state_opt {
        open_settings_window(&st);
    }
}

pub fn run_tray_loop(state: Arc<AppState>, open_on_start: bool) -> Result<(), String> {
    unsafe {
        let hinst = GetModuleHandleW(ptr::null());
        let cls_name = win32::to_wide("G10SRemapper_TrayWindow");
        let wc = WndClassExW {
            cb_size: std::mem::size_of::<WndClassExW>() as u32,
            style: 0,
            lpfn_wnd_proc: Some(tray_wnd_proc),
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

        let title = win32::to_wide("G10SRemapper");
        let hwnd = CreateWindowExW(
            0,
            cls_name.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return Err("Failed to create hidden tray window".to_string());
        }

        let icon_active = win32::create_programmatic_tray_icon(false);
        let icon_paused = win32::create_programmatic_tray_icon(true);
        let tb_msg_w = win32::to_wide("TaskbarCreated");
        let taskbar_created_msg = RegisterWindowMessageW(tb_msg_w.as_ptr());

        state.tray_hwnd.store(hwnd as u64, Ordering::Release);
        state
            .tray_refresh_msg
            .store(WM_TRAY_REFRESH, Ordering::Release);

        {
            let mut slot = tray_slot().lock().unwrap();
            *slot = Some(TrayRuntime {
                state: Arc::clone(&state),
                hwnd: hwnd as usize,
                icon_active: icon_active as usize,
                icon_paused: icon_paused as usize,
                taskbar_created_msg,
                last_open: None,
            });
        }

        add_or_update_tray_icon(NIM_ADD);

        if open_on_start {
            open_settings_window(&state);
        }

        let mut msg = Msg::default();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        delete_tray_icon();
        DestroyWindow(hwnd);

        let mut slot = tray_slot().lock().unwrap();
        if let Some(rt) = slot.take() {
            if rt.icon_active != 0 {
                DestroyIcon(rt.icon_active as HICON);
            }
            if rt.icon_paused != 0 {
                DestroyIcon(rt.icon_paused as HICON);
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TrayLabels {
    open_settings: &'static str,
    switch_profile: &'static str,
    pause_toggle: &'static str,
    autostart: &'static str,
    exit: &'static str,
}

fn tray_labels_for_lang(lang: &str, paused: bool) -> TrayLabels {
    TrayLabels {
        open_settings: crate::i18n::tr(lang, "trayOpenSettings"),
        switch_profile: crate::i18n::tr(lang, "traySwitchProfile"),
        pause_toggle: if paused {
            crate::i18n::tr(lang, "trayResume")
        } else {
            crate::i18n::tr(lang, "trayPause")
        },
        autostart: crate::i18n::tr(lang, "trayAutostart"),
        exit: crate::i18n::tr(lang, "trayExit"),
    }
}

fn format_tray_tooltip_for_lang(lang: &str, paused: bool, active_profile: &str) -> String {
    let display_profile = crate::config::localized_profile_name_for_lang(active_profile, lang);
    let key = if paused {
        "trayTooltipPausedFmt"
    } else {
        "trayTooltipActiveFmt"
    };
    crate::i18n::tr_fmt(lang, key, &[("profile", display_profile)])
}

#[cfg(test)]
fn tray_labels(is_english: bool, paused: bool) -> TrayLabels {
    tray_labels_for_lang(if is_english { "en" } else { "ko" }, paused)
}

#[cfg(test)]
fn format_tray_tooltip(is_english: bool, paused: bool, active_profile: &str) -> String {
    format_tray_tooltip_for_lang(if is_english { "en" } else { "ko" }, paused, active_profile)
}

fn build_notify_icon_data(rt: &TrayRuntime) -> NotifyIconDataW {
    let mut nid: NotifyIconDataW = unsafe { std::mem::zeroed() };
    nid.cb_size = std::mem::size_of::<NotifyIconDataW>() as u32;
    nid.h_wnd = rt.hwnd as HWND;
    nid.u_id = TRAY_ICON_ID;
    nid.u_flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.u_callback_message = WM_TRAY_CALLBACK;
    let paused = rt.state.is_paused();
    nid.h_icon = if paused {
        rt.icon_paused as HICON
    } else {
        rt.icon_active as HICON
    };

    let (lang, active_profile) = {
        let cfg = rt.state.config.read().unwrap();
        (cfg.language.clone(), cfg.active_profile.clone())
    };
    let tip_text = format_tray_tooltip_for_lang(&lang, paused, &active_profile);
    let wide = win32::to_wide(&tip_text);
    let max_copy = wide.len().min(nid.sz_tip.len() - 1);
    nid.sz_tip[..max_copy].copy_from_slice(&wide[..max_copy]);
    nid.sz_tip[max_copy] = 0;
    nid
}

fn add_or_update_tray_icon(action: u32) {
    if let Ok(guard) = tray_slot().lock() {
        if let Some(rt) = guard.as_ref() {
            let nid = build_notify_icon_data(rt);
            unsafe {
                Shell_NotifyIconW(action, &nid);
            }
        }
    }
}

fn delete_tray_icon() {
    if let Ok(guard) = tray_slot().lock() {
        if let Some(rt) = guard.as_ref() {
            let mut nid: NotifyIconDataW = unsafe { std::mem::zeroed() };
            nid.cb_size = std::mem::size_of::<NotifyIconDataW>() as u32;
            nid.h_wnd = rt.hwnd as HWND;
            nid.u_id = TRAY_ICON_ID;
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
    }
}

fn show_tray_context_menu(hwnd: HWND) {
    let (state, profiles, active_profile, lang) = {
        let guard = tray_slot().lock().unwrap();
        let Some(rt) = guard.as_ref() else {
            return;
        };
        let cfg = rt.state.config.read().unwrap();
        let names: Vec<String> = cfg.profiles.iter().map(|p| p.name.clone()).collect();
        (
            Arc::clone(&rt.state),
            names,
            cfg.active_profile.clone(),
            cfg.language.clone(),
        )
    };
    let paused = state.is_paused();
    let labels = tray_labels_for_lang(&lang, paused);

    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let sub_profiles = CreatePopupMenu();

        let s_open = win32::to_wide(labels.open_settings);
        AppendMenuW(menu, MF_STRING, CMD_OPEN_SETTINGS, s_open.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());

        if !sub_profiles.is_null() {
            for (idx, pname) in profiles.iter().enumerate() {
                let display_name = crate::config::localized_profile_name_for_lang(pname, &lang);
                let w = win32::to_wide(display_name);
                let flag = if *pname == active_profile {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING | MF_UNCHECKED
                };
                AppendMenuW(sub_profiles, flag, CMD_PROFILE_BASE + idx, w.as_ptr());
            }
            let s_prof = win32::to_wide(labels.switch_profile);
            AppendMenuW(menu, MF_POPUP, sub_profiles as usize, s_prof.as_ptr());
        }

        let s_pause = win32::to_wide(labels.pause_toggle);
        let pause_flag = if paused {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        AppendMenuW(menu, pause_flag, CMD_TOGGLE_PAUSE, s_pause.as_ptr());

        let s_auto = win32::to_wide(labels.autostart);
        let auto_flag = if win32::get_autostart_enabled() {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        AppendMenuW(menu, auto_flag, CMD_TOGGLE_AUTOSTART, s_auto.as_ptr());

        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        let s_exit = win32::to_wide(labels.exit);
        AppendMenuW(menu, MF_STRING, CMD_EXIT, s_exit.as_ptr());

        let mut pt = Point::default();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            ptr::null(),
        ) as usize;
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);

        handle_tray_command(hwnd, &state, &profiles, cmd);
    }
}

fn handle_tray_command(hwnd: HWND, state: &AppState, profiles: &[String], cmd: usize) {
    if cmd == 0 {
        return;
    }
    match cmd {
        CMD_OPEN_SETTINGS => open_settings_window(state),
        CMD_TOGGLE_PAUSE => {
            let next = !state.is_paused();
            state.set_paused(next);
        }
        CMD_TOGGLE_AUTOSTART => {
            let next = !win32::get_autostart_enabled();
            let _ = win32::set_autostart_enabled(next);
            add_or_update_tray_icon(NIM_MODIFY);
        }
        CMD_EXIT => {
            state.shutdown.store(true, Ordering::Release);
            unsafe {
                PostMessageW(hwnd, win32::WM_CLOSE, 0, 0);
                PostQuitMessage(0);
            }
        }
        c if c >= CMD_PROFILE_BASE => {
            let idx = c - CMD_PROFILE_BASE;
            if let Some(name) = profiles.get(idx) {
                let mut cfg = state.config.read().unwrap().clone();
                if cfg.switch_profile(name).is_ok() {
                    let _ = state.apply_config(cfg, true);
                }
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    let tb_msg = tray_slot()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|rt| rt.taskbar_created_msg))
        .unwrap_or(0);

    if tb_msg != 0 && msg == tb_msg {
        add_or_update_tray_icon(NIM_ADD);
        return 0;
    }

    match msg {
        WM_TRAY_CALLBACK => {
            let event_msg = (l_param as u32) & 0xFFFF;
            match event_msg {
                WM_LBUTTONUP => {
                    open_settings_debounced();
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    show_tray_context_menu(hwnd);
                }
                _ => {}
            }
            0
        }
        WM_OPEN_SETTINGS => {
            open_settings_debounced();
            0
        }
        WM_TRAY_REFRESH => {
            add_or_update_tray_icon(NIM_MODIFY);
            0
        }
        WM_COMMAND => 0,
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_tooltip_and_labels_follow_language_and_pause_state() {
        assert_eq!(
            format_tray_tooltip(false, false, "기본"),
            "G10S Remapper (활성) [기본]"
        );
        assert_eq!(
            format_tray_tooltip(false, true, "기본"),
            "G10S Remapper (일시 정지) [기본]"
        );
        assert_eq!(
            format_tray_tooltip(true, false, "Default"),
            "G10S Remapper (Active) [Default]"
        );
        assert_eq!(
            format_tray_tooltip(true, false, "기본"),
            "G10S Remapper (Active) [Default]"
        );
        assert_eq!(
            format_tray_tooltip(true, true, "Default"),
            "G10S Remapper (Paused) [Default]"
        );
        assert_eq!(
            format_tray_tooltip(true, true, "기본"),
            "G10S Remapper (Paused) [Default]"
        );

        let ko_active = tray_labels(false, false);
        assert_eq!(ko_active.open_settings, "설정 열기");
        assert_eq!(ko_active.switch_profile, "프로필 전환");
        assert_eq!(ko_active.pause_toggle, "리매핑 일시 정지");
        assert_eq!(ko_active.autostart, "Windows 시작 시 자동 실행");
        assert_eq!(ko_active.exit, "종료");

        let ko_paused = tray_labels(false, true);
        assert_eq!(ko_paused.pause_toggle, "리매핑 재개");

        let en_active = tray_labels(true, false);
        assert_eq!(en_active.open_settings, "Open Settings");
        assert_eq!(en_active.switch_profile, "Switch Profile");
        assert_eq!(en_active.pause_toggle, "Pause Remapping");
        assert_eq!(en_active.autostart, "Start with Windows");
        assert_eq!(en_active.exit, "Exit");

        let en_paused = tray_labels(true, true);
        assert_eq!(en_paused.pause_toggle, "Resume Remapping");

        for meta in crate::i18n::SUPPORTED_LANGUAGES {
            let active = tray_labels_for_lang(meta.code, false);
            let paused = tray_labels_for_lang(meta.code, true);
            assert!(!active.open_settings.is_empty());
            assert!(!active.switch_profile.is_empty());
            assert!(!active.pause_toggle.is_empty());
            assert!(!paused.pause_toggle.is_empty());
            assert_ne!(active.pause_toggle, paused.pause_toggle);
            assert!(!active.autostart.is_empty());
            assert!(!active.exit.is_empty());

            let tip_default = format_tray_tooltip_for_lang(meta.code, false, "기본");
            let tip_paused = format_tray_tooltip_for_lang(meta.code, true, "기본");
            let tip_custom = format_tray_tooltip_for_lang(meta.code, false, "HTPC");
            assert!(tip_default.starts_with("G10S Remapper "));
            assert!(tip_paused.starts_with("G10S Remapper "));
            assert_ne!(tip_default, tip_paused);
            assert!(tip_custom.ends_with("[HTPC]"));
        }

        let def_cfg = crate::config::Config::default();
        assert_eq!(
            format_tray_tooltip_for_lang(&def_cfg.language, false, &def_cfg.active_profile),
            "G10S Remapper (Active) [Default]"
        );
        assert_eq!(
            format_tray_tooltip(false, false, &def_cfg.active_profile),
            "G10S Remapper (활성) [기본]"
        );
    }
}
