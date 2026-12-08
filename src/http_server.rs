//! 내장 HTTP/1.1 로컬 서버 (`127.0.0.1:0` + 세션 토큰 인증).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use crate::actions::{Action, WorkerMsg};
use crate::buttons::{ALL_BUTTONS, UNSUPPORTED_BUTTONS};
use crate::config::Config;
use crate::device_match::extract_vid_pid_from_path;
use crate::i18n;
use crate::icon_art;
use crate::json::{parse_json, to_json_compact, JsonValue};
use crate::state::AppState;
use crate::trigger_engine::TriggerKind;
use crate::win32;
use crate::winusb_mi02::{self, ElevatedCliOutcome};

const UI_HTML: &str = include_str!("ui.html");
const REMOTE_IMG_PNG: &[u8] = include_bytes!("assets/g10s-pro-bt.png");

static APP_ICON_256_PNG: OnceLock<Vec<u8>> = OnceLock::new();
static APP_ICON_64_PNG: OnceLock<Vec<u8>> = OnceLock::new();
static APP_ICON_ICO: OnceLock<Vec<u8>> = OnceLock::new();

fn app_icon_256_png() -> &'static [u8] {
    APP_ICON_256_PNG.get_or_init(|| {
        let rgba = icon_art::render_icon_rgba(false, 256);
        icon_art::encode_rgba_png(256, 256, &rgba)
    })
}

fn app_icon_64_png() -> &'static [u8] {
    APP_ICON_64_PNG.get_or_init(|| {
        let rgba = icon_art::render_icon_rgba(false, 64);
        icon_art::encode_rgba_png(64, 64, &rgba)
    })
}

fn app_icon_ico() -> &'static [u8] {
    APP_ICON_ICO.get_or_init(|| icon_art::encode_multi_ico(false))
}
const MAX_BODY_BYTES: usize = 1024 * 1024;
const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_CONCURRENT_CLIENTS: usize = 32;

struct ActiveClientGuard(Arc<AtomicUsize>);

impl Drop for ActiveClientGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

pub struct HttpServerHandle {
    pub port: u16,
    stop_flag: Arc<AtomicBool>,
    state: Arc<AppState>,
    join: Option<thread::JoinHandle<()>>,
}

impl HttpServerHandle {
    pub fn stop(mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.state.shutdown.store(true, Ordering::Release);
        self.state.events_cvar.notify_all();
        if self.port != 0 {
            let _ = TcpStream::connect(("127.0.0.1", self.port));
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

pub fn start_http_server(state: Arc<AppState>) -> Result<HttpServerHandle, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to bind built-in HTTP server: {}", e))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed to resolve bound port: {}", e))?
        .port();
    state.port.store(port as u32, Ordering::Release);

    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop_flag);
    let state_clone = Arc::clone(&state);
    let active_clients = Arc::new(AtomicUsize::new(0));

    let join = thread::Builder::new()
        .name("g10s-http-server".to_string())
        .spawn(move || {
            // 순수 블로킹 accept(): 유휴 시 CPU/깨어남 0% 유지
            while !stop_clone.load(Ordering::Acquire) && !state_clone.shutdown.load(Ordering::Acquire)
            {
                match listener.accept() {
                    Ok((stream, _addr)) => {
                        if stop_clone.load(Ordering::Acquire)
                            || state_clone.shutdown.load(Ordering::Acquire)
                        {
                            break;
                        }
                        if active_clients.load(Ordering::Acquire) >= MAX_CONCURRENT_CLIENTS {
                            drop(stream);
                            continue;
                        }
                        active_clients.fetch_add(1, Ordering::AcqRel);
                        let guard = ActiveClientGuard(Arc::clone(&active_clients));
                        let st = Arc::clone(&state_clone);
                        thread::spawn(move || {
                            let _guard = guard;
                            handle_client(stream, &st);
                        });
                    }
                    Err(_) => {
                        if stop_clone.load(Ordering::Acquire)
                            || state_clone.shutdown.load(Ordering::Acquire)
                        {
                            break;
                        }
                        thread::sleep(Duration::from_millis(20));
                    }
                }
            }
        })
        .map_err(|e| format!("Failed to start HTTP server thread: {}", e))?;

    Ok(HttpServerHandle {
        port,
        stop_flag,
        state,
        join: Some(join),
    })
}

struct HttpRequest {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

struct HttpResponse {
    status_code: u16,
    status_text: &'static str,
    content_type: &'static str,
    extra_headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

impl HttpResponse {
    fn json(status_code: u16, val: &JsonValue) -> Self {
        let status_text = match status_code {
            200 => "OK",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            409 => "Conflict",
            413 => "Payload Too Large",
            _ => "Internal Server Error",
        };
        HttpResponse {
            status_code,
            status_text,
            content_type: "application/json; charset=utf-8",
            extra_headers: Vec::new(),
            body: to_json_compact(val).into_bytes(),
        }
    }

    fn json_err(status_code: u16, msg: &str) -> Self {
        Self::json(
            status_code,
            &JsonValue::object(vec![("error", JsonValue::String(msg.to_string()))]),
        )
    }

    fn html(html: String) -> Self {
        HttpResponse {
            status_code: 200,
            status_text: "OK",
            content_type: "text/html; charset=utf-8",
            extra_headers: Vec::new(),
            body: html.into_bytes(),
        }
    }

    fn png(bytes: &[u8]) -> Self {
        HttpResponse {
            status_code: 200,
            status_text: "OK",
            content_type: "image/png",
            extra_headers: Vec::new(),
            body: bytes.to_vec(),
        }
    }

    fn ico(bytes: &[u8]) -> Self {
        HttpResponse {
            status_code: 200,
            status_text: "OK",
            content_type: "image/x-icon",
            extra_headers: Vec::new(),
            body: bytes.to_vec(),
        }
    }
}

fn handle_client(mut stream: TcpStream, state: &AppState) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let resp = match read_http_request(&mut stream) {
        Ok(req) => route_request(&req, state),
        Err(err_resp) => err_resp,
    };

    let mut header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n",
        resp.status_code,
        resp.status_text,
        resp.content_type,
        resp.body.len()
    );
    for (k, v) in &resp.extra_headers {
        header.push_str(k);
        header.push_str(": ");
        header.push_str(v);
        header.push_str("\r\n");
    }
    header.push_str("\r\n");

    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(&resp.body);
    let _ = stream.flush();
}

fn read_http_request(stream: &mut TcpStream) -> Result<HttpRequest, HttpResponse> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    let header_end;

    loop {
        match stream.read(&mut chunk) {
            Ok(0) => {
                return Err(HttpResponse::json_err(400, "Empty HTTP request"));
            }
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
                if buf.len() > MAX_HEADER_BYTES {
                    return Err(HttpResponse::json_err(413, "HTTP headers too large"));
                }
            }
            Err(_) => {
                return Err(HttpResponse::json_err(400, "Request read failed or timed out"));
            }
        }
    }

    let header_str = std::str::from_utf8(&buf[..header_end - 4])
        .map_err(|_| HttpResponse::json_err(400, "Invalid header encoding"))?;
    let mut lines = header_str.split("\r\n");
    let req_line = lines
        .next()
        .ok_or_else(|| HttpResponse::json_err(400, "Missing request line"))?;
    let mut parts = req_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| HttpResponse::json_err(400, "Missing HTTP method"))?
        .to_ascii_uppercase();
    let target = parts
        .next()
        .ok_or_else(|| HttpResponse::json_err(400, "Missing request path"))?;

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.to_string(), String::new()),
    };

    let mut headers = Vec::new();
    let mut content_len = 0usize;
    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            let k = name.trim().to_ascii_lowercase();
            let v = val.trim().to_string();
            if k == "content-length" {
                content_len = v.parse::<usize>().map_err(|_| {
                    HttpResponse::json_err(400, "Invalid Content-Length header")
                })?;
                if content_len > MAX_BODY_BYTES {
                    return Err(HttpResponse::json_err(413, "Request body too large"));
                }
            }
            headers.push((k, v));
        }
    }

    let mut body = Vec::with_capacity(content_len);
    if buf.len() > header_end {
        let take = (buf.len() - header_end).min(content_len);
        body.extend_from_slice(&buf[header_end..header_end + take]);
    }
    while body.len() < content_len {
        let mut rem = vec![0u8; (content_len - body.len()).min(8192)];
        match stream.read(&mut rem) {
            Ok(0) | Err(_) => {
                return Err(HttpResponse::json_err(400, "Incomplete request body"));
            }
            Ok(n) => body.extend_from_slice(&rem[..n]),
        }
    }

    Ok(HttpRequest {
        method,
        path,
        query,
        headers,
        body,
    })
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|w| w == needle)
}

fn header_value<'a>(req: &'a HttpRequest, name_lower: &str) -> Option<&'a str> {
    req.headers
        .iter()
        .find(|(k, _)| k == name_lower)
        .map(|(_, v)| v.as_str())
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(v);
            }
        }
    }
    None
}

fn decode_query_value(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex_str, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_allowed_loopback_host(host_header: &str, expected_port: u16) -> bool {
    let h = host_header.trim().to_ascii_lowercase();
    if expected_port == 0 {
        return h.starts_with("127.0.0.1") || h.starts_with("localhost");
    }
    h == format!("127.0.0.1:{}", expected_port) || h == format!("localhost:{}", expected_port)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn route_request(req: &HttpRequest, state: &AppState) -> HttpResponse {
    let port = state.port.load(Ordering::Acquire) as u16;
    if let Some(host) = header_value(req, "host") {
        if !is_allowed_loopback_host(host, port) {
            return HttpResponse::json_err(403, "Host header not allowed");
        }
    }

    let provided_token = header_value(req, "x-auth-token")
        .or_else(|| query_param(&req.query, "t"))
        .unwrap_or("");
    if !constant_time_eq(provided_token.as_bytes(), state.auth_token.as_bytes()) {
        return HttpResponse::json_err(401, "Valid session token is required");
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") => {
            state.touch_ui_heartbeat();
            let (lang, advanced_mode) = {
                let cfg = state.config.read().unwrap();
                (cfg.language.clone(), cfg.advanced_mode)
            };
            let doc_title = i18n::escape_html_text(i18n::tr(&lang, "documentTitle"));
            let initial_locale =
                i18n::escape_json_for_inline_script(&i18n::locale_json_compact(&lang));
            let en_locale =
                i18n::escape_json_for_inline_script(&i18n::locale_json_compact("en"));
            let supported_langs = i18n::escape_json_for_inline_script(&to_json_compact(
                &i18n::supported_languages_json(),
            ));
            let body_class = if advanced_mode { "advanced-mode" } else { "" };
            let initial_adv = if advanced_mode { "true" } else { "false" };
            let rendered = UI_HTML
                .replace("__G10S_TOKEN__", &state.auth_token)
                .replace("__G10S_HTML_LANG__", &lang)
                .replace("__G10S_DOC_TITLE__", &doc_title)
                .replace("__G10S_BODY_CLASS__", body_class)
                .replace("__G10S_INITIAL_LANG__", &lang)
                .replace("__G10S_INITIAL_ADVANCED__", initial_adv)
                .replace("__G10S_INITIAL_LOCALE__", &initial_locale)
                .replace("__G10S_EN_LOCALE__", &en_locale)
                .replace("__G10S_SUPPORTED_LANGS__", &supported_langs);
            HttpResponse::html(rendered)
        }
        ("GET", "/assets/g10s-pro-bt.png") => HttpResponse::png(REMOTE_IMG_PNG),
        ("GET", "/assets/app-icon-256.png") => HttpResponse::png(app_icon_256_png()),
        ("GET", "/assets/app-icon-64.png") => HttpResponse::png(app_icon_64_png()),
        ("GET", "/assets/app-icon.ico") => HttpResponse::ico(app_icon_ico()),
        ("GET", "/api/locale") => handle_get_locale(&req.query),
        ("GET", "/api/status") => {
            state.touch_ui_heartbeat();
            state.check_watchdogs();
            handle_get_status(state)
        }
        ("GET", "/api/config") => {
            state.touch_ui_heartbeat();
            let cfg = state.config.read().unwrap().clone();
            HttpResponse::json(200, &cfg.to_json())
        }
        ("POST", "/api/config") => {
            state.touch_ui_heartbeat();
            handle_post_config(&req.body, state)
        }
        ("POST", "/api/config/import") => {
            state.touch_ui_heartbeat();
            handle_post_import(&req.body, state)
        }
        ("GET", "/api/config/export") => {
            let cfg = state.config.read().unwrap().clone();
            let mut resp = HttpResponse::json(200, &cfg.to_json());
            resp.extra_headers.push((
                "Content-Disposition",
                "attachment; filename=\"g10s-remapper-config.json\"".to_string(),
            ));
            resp
        }
        ("POST", "/api/profile/switch") => handle_profile_switch(&req.body, state),
        ("POST", "/api/profile/clone") => {
            state.touch_ui_heartbeat();
            handle_profile_clone(&req.body, state)
        }
        ("POST", "/api/pause") => handle_pause(&req.body, state),
        ("POST", "/api/recording") => handle_recording(&req.body, state),
        ("POST", "/api/learn") => {
            state.touch_ui_heartbeat();
            handle_learn(&req.body, state)
        }
        ("POST", "/api/autostart") => handle_autostart(&req.body, state),
        ("POST", "/api/window/fit") => handle_window_fit(&req.body),
        ("POST", "/api/test_action") => handle_test_action(&req.body, state),
        ("POST", "/api/mi02/install_winusb") => handle_mi02_driver_action(state, true),
        ("POST", "/api/mi02/restore_hid") => handle_mi02_driver_action(state, false),
        ("GET", "/api/devices") => handle_get_devices(state),
        ("GET", "/api/events") => handle_get_events(&req.query, state),
        ("POST", "/api/events/clear") => {
            state.clear_events();
            HttpResponse::json(200, &JsonValue::object(vec![("ok", JsonValue::Bool(true))]))
        }
        _ => HttpResponse::json_err(404, "API endpoint not found"),
    }
}

fn handle_get_locale(query: &str) -> HttpResponse {
    let Some(raw) = query_param(query, "lang") else {
        return HttpResponse::json_err(400, "'lang' query parameter is required");
    };
    let decoded = decode_query_value(raw);
    let code = match i18n::normalize_language(&decoded) {
        Ok(c) => c,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    let meta = i18n::language_meta(&code);
    let locale = i18n::locale_json_value(&code).clone();
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("ok", JsonValue::Bool(true)),
            ("language", JsonValue::String(code)),
            ("meta", i18n::language_meta_json(meta)),
            ("locale", locale),
        ]),
    )
}

fn handle_get_events(query: &str, state: &AppState) -> HttpResponse {
    state.touch_ui_heartbeat();
    state.check_watchdogs();
    let since = query_param(query, "since")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let det_since = query_param(query, "det_since")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(since);
    let expected_ver = query_param(query, "state_ver").and_then(|s| s.parse::<u64>().ok());
    let wait_ms = query_param(query, "wait")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    let (events, det_seq, det_btn, cur_ver) =
        state.wait_for_updates(since, det_since, expected_ver, wait_ms);

    let (active_profile, language, advanced_mode) = {
        let cfg = state.config.read().unwrap();
        (cfg.active_profile.clone(), cfg.language.clone(), cfg.advanced_mode)
    };
    let mi02_active = state.is_mi02_winusb_active();
    let extra = usize::from(mi02_active);
    let (target_cnt, total_cnt) = {
        let devs = state.devices.read().unwrap();
        (devs.iter().filter(|d| d.is_target).count() + extra, devs.len() + extra)
    };

    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            (
                "events",
                JsonValue::Array(events.iter().map(|e| e.to_json()).collect()),
            ),
            ("last_detected_seq", JsonValue::Number(det_seq as f64)),
            (
                "last_detected_button",
                match det_btn {
                    Some(b) => JsonValue::String(b),
                    None => JsonValue::Null,
                },
            ),
            ("state_version", JsonValue::Number(cur_ver as f64)),
            ("paused", JsonValue::Bool(state.is_paused())),
            ("recording_shortcut", JsonValue::Bool(state.is_recording())),
            ("learn_mode", JsonValue::Bool(state.is_learn_mode())),
            ("mi02_winusb_active", JsonValue::Bool(mi02_active)),
            (
                "mi02_isolation_state",
                JsonValue::String(state.mi02_isolation_state().to_string()),
            ),
            ("language", JsonValue::String(language)),
            ("advanced_mode", JsonValue::Bool(advanced_mode)),
            ("active_profile", JsonValue::String(active_profile)),
            ("target_device_count", JsonValue::Number(target_cnt as f64)),
            ("total_device_count", JsonValue::Number(total_cnt as f64)),
        ]),
    )
}

fn handle_test_action(body: &[u8], state: &AppState) -> HttpResponse {
    let text = match parse_body_str(body) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let val = match parse_json(text) {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    let trigger = match val.get("trigger") {
        None | Some(JsonValue::Null) => None,
        Some(v) => match v.as_str().and_then(TriggerKind::parse) {
            Some(tr) => Some(tr),
            None => {
                return HttpResponse::json_err(
                    400,
                    "Invalid trigger value (expected 'single', 'double', or 'long')",
                )
            }
        },
    };
    let action_val = val
        .get("action")
        .filter(|v| v.as_object().is_some())
        .unwrap_or(&val);
    let action = match Action::from_json(action_val) {
        Ok(a) => a,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    let lang = state.config.read().unwrap().language.clone();
    if action.is_passthrough() || matches!(action, Action::Block) {
        let msg = i18n::tr(&lang, "apiTestNoInject");
        return HttpResponse::json(
            200,
            &JsonValue::object(vec![
                ("ok", JsonValue::Bool(true)),
                ("executed", JsonValue::Bool(false)),
                ("message", JsonValue::String(msg.to_string())),
            ]),
        );
    }
    let desc = i18n::describe_action(&lang, &action);
    let trig_prefix = trigger
        .map(|t| format!("{} ", i18n::trigger_monitor_tag(&lang, t)))
        .unwrap_or_default();
    let detail = format!("{}{}", trig_prefix, desc);
    let msg = i18n::tr_fmt(&lang, "apiTestExecutedFmt", &[("detail", &detail)]);
    let _ = state
        .worker_tx
        .send(WorkerMsg::TestAction { action, trigger });
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("ok", JsonValue::Bool(true)),
            ("executed", JsonValue::Bool(true)),
            ("message", JsonValue::String(msg)),
        ]),
    )
}

fn handle_get_status(state: &AppState) -> HttpResponse {
    state.refresh_mi02_presence();
    let cfg = state.config.read().unwrap().clone();
    let devices = state.devices.read().unwrap().clone();
    let mi02_active = state.is_mi02_winusb_active();
    let mi02_path = state.mi02_winusb_path.read().unwrap().clone();
    let extra = usize::from(mi02_active);
    let target_count = devices.iter().filter(|d| d.is_target).count() + extra;
    let total_count = devices.len() + extra;
    let autostart = win32::get_autostart_enabled();

    let buttons_json: Vec<JsonValue> = ALL_BUTTONS
        .iter()
        .map(|b| {
            JsonValue::object(vec![
                ("key", JsonValue::String(b.key.to_string())),
                ("label", JsonValue::String(b.label.to_string())),
                ("label_en", JsonValue::String(b.label_en.to_string())),
                ("channel", JsonValue::String(b.channel.label_ko().to_string())),
                ("channel_en", JsonValue::String(b.channel.label_en().to_string())),
                ("code_hint", JsonValue::String(b.code_hint.to_string())),
                (
                    "interface_hint",
                    JsonValue::String(b.interface_hint.to_string()),
                ),
                ("description", JsonValue::String(b.description.to_string())),
                ("description_en", JsonValue::String(b.description_en.to_string())),
            ])
        })
        .collect();

    let unsupported_json: Vec<JsonValue> = UNSUPPORTED_BUTTONS
        .iter()
        .map(|u| {
            JsonValue::object(vec![
                ("key", JsonValue::String(u.key.to_string())),
                ("label", JsonValue::String(u.label.to_string())),
                ("label_en", JsonValue::String(u.label_en.to_string())),
                ("reason", JsonValue::String(u.reason.to_string())),
                ("reason_en", JsonValue::String(u.reason_en.to_string())),
            ])
        })
        .collect();

    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            (
                "state_version",
                JsonValue::Number(state.state_version.load(Ordering::Acquire) as f64),
            ),
            ("paused", JsonValue::Bool(state.is_paused())),
            ("recording_shortcut", JsonValue::Bool(state.is_recording())),
            ("learn_mode", JsonValue::Bool(state.is_learn_mode())),
            ("mi02_winusb_active", JsonValue::Bool(mi02_active)),
            (
                "mi02_isolation_state",
                JsonValue::String(state.mi02_isolation_state().to_string()),
            ),
            (
                "mi02_winusb_path",
                match mi02_path {
                    Some(p) => JsonValue::String(p),
                    None => JsonValue::Null,
                },
            ),
            ("autostart", JsonValue::Bool(autostart)),
            ("language", JsonValue::String(cfg.language.clone())),
            ("advanced_mode", JsonValue::Bool(cfg.advanced_mode)),
            ("supported_languages", i18n::supported_languages_json()),
            (
                "active_profile",
                JsonValue::String(cfg.active_profile.clone()),
            ),
            (
                "double_press_ms",
                JsonValue::Number(cfg.double_press_ms as f64),
            ),
            ("long_press_ms", JsonValue::Number(cfg.long_press_ms as f64)),
            (
                "port",
                JsonValue::Number(state.port.load(Ordering::Acquire) as f64),
            ),
            ("target_device_count", JsonValue::Number(target_count as f64)),
            (
                "total_device_count",
                JsonValue::Number(total_count as f64),
            ),
            (
                "config_path",
                JsonValue::String(
                    state
                        .config_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "(In-memory mode)".to_string()),
                ),
            ),
            ("config", cfg.to_json()),
            ("buttons", JsonValue::Array(buttons_json)),
            ("unsupported_buttons", JsonValue::Array(unsupported_json)),
        ]),
    )
}

fn parse_body_str(body: &[u8]) -> Result<&str, HttpResponse> {
    std::str::from_utf8(body).map_err(|_| HttpResponse::json_err(400, "Body must be valid UTF-8"))
}

fn handle_post_config(body: &[u8], state: &AppState) -> HttpResponse {
    let text = match parse_body_str(body) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let val = match parse_json(text) {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    match val.get("language") {
        None | Some(JsonValue::Null) => {}
        Some(lv) => {
            let Some(s) = lv.as_str() else {
                return HttpResponse::json_err(400, "'language' field must be a language code string");
            };
            if let Err(e) = i18n::normalize_language(s) {
                return HttpResponse::json_err(400, &e);
            }
        }
    }
    let cfg = match Config::from_json(&val) {
        Ok(c) => c,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    if let Err(e) = state.apply_config(cfg.clone(), true) {
        return HttpResponse::json_err(500, &e);
    }
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("ok", JsonValue::Bool(true)),
            ("config", cfg.to_json()),
        ]),
    )
}

fn handle_post_import(body: &[u8], state: &AppState) -> HttpResponse {
    let text = match parse_body_str(body) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let val = match parse_json(text) {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    let target_val = val.get("config").unwrap_or(&val);
    let cfg = match Config::from_json(target_val) {
        Ok(c) => c,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    if let Err(e) = state.apply_config(cfg.clone(), true) {
        return HttpResponse::json_err(500, &e);
    }
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("ok", JsonValue::Bool(true)),
            ("config", cfg.to_json()),
        ]),
    )
}

fn handle_profile_switch(body: &[u8], state: &AppState) -> HttpResponse {
    let text = match parse_body_str(body) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let val = match parse_json(text) {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    let Some(name) = val.get("name").and_then(|x| x.as_str()) else {
        return HttpResponse::json_err(400, "'name' field is required");
    };
    let mut cfg = state.config.read().unwrap().clone();
    if let Err(e) = cfg.switch_profile(name) {
        return HttpResponse::json_err(400, &e);
    }
    if let Err(e) = state.apply_config(cfg.clone(), true) {
        return HttpResponse::json_err(500, &e);
    }
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("ok", JsonValue::Bool(true)),
            ("active_profile", JsonValue::String(cfg.active_profile)),
        ]),
    )
}

fn handle_profile_clone(body: &[u8], state: &AppState) -> HttpResponse {
    let text = match parse_body_str(body) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let val = match parse_json(text) {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    if val.as_object().is_none() {
        return HttpResponse::json_err(400, "JSON object body is required");
    }
    let Some(name) = val.get("name").and_then(|x| x.as_str()) else {
        return HttpResponse::json_err(400, "'name' string field is required");
    };
    let source = match val.get("source") {
        None | Some(JsonValue::Null) => None,
        Some(JsonValue::String(s)) => {
            if s.is_empty() {
                None
            } else {
                Some(s.as_str())
            }
        }
        Some(_) => {
            return HttpResponse::json_err(400, "'source' field must be a string or null");
        }
    };
    let activate = match val.get("activate") {
        None | Some(JsonValue::Null) => true,
        Some(JsonValue::Bool(b)) => *b,
        Some(_) => return HttpResponse::json_err(400, "'activate' field must be a boolean"),
    };

    let mut cfg = state.config.read().unwrap().clone();
    if let Err(e) = cfg.clone_profile(source, name, activate) {
        return HttpResponse::json_err(400, &e);
    }
    if let Err(e) = state.apply_config(cfg.clone(), true) {
        return HttpResponse::json_err(500, &e);
    }

    let created_name = name.trim().to_string();
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("ok", JsonValue::Bool(true)),
            ("name", JsonValue::String(created_name)),
            (
                "source",
                match source {
                    Some(s) => JsonValue::String(s.to_string()),
                    None => JsonValue::Null,
                },
            ),
            (
                "active_profile",
                JsonValue::String(cfg.active_profile.clone()),
            ),
            (
                "state_version",
                JsonValue::Number(state.state_version.load(Ordering::Acquire) as f64),
            ),
            ("config", cfg.to_json()),
        ]),
    )
}

fn handle_pause(body: &[u8], state: &AppState) -> HttpResponse {
    let text = match parse_body_str(body) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let val = match parse_json(text) {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    let Some(paused) = val.get("paused").and_then(|x| x.as_bool()) else {
        return HttpResponse::json_err(400, "'paused' boolean field is required");
    };
    state.set_paused(paused);
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("ok", JsonValue::Bool(true)),
            ("paused", JsonValue::Bool(paused)),
        ]),
    )
}

fn handle_recording(body: &[u8], state: &AppState) -> HttpResponse {
    let text = match parse_body_str(body) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let val = match parse_json(text) {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    let Some(recording) = val.get("recording").and_then(|x| x.as_bool()) else {
        return HttpResponse::json_err(400, "'recording' boolean field is required");
    };
    state.set_recording(recording);
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("ok", JsonValue::Bool(true)),
            ("recording_shortcut", JsonValue::Bool(recording)),
        ]),
    )
}

fn handle_learn(body: &[u8], state: &AppState) -> HttpResponse {
    let text = match parse_body_str(body) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let val = match parse_json(text) {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    let Some(learn) = val.get("learn").and_then(|x| x.as_bool()) else {
        return HttpResponse::json_err(400, "'learn' boolean field is required");
    };
    state.set_learn_mode(learn);
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("ok", JsonValue::Bool(true)),
            ("learn_mode", JsonValue::Bool(learn)),
        ]),
    )
}

fn handle_autostart(body: &[u8], state: &AppState) -> HttpResponse {
    let text = match parse_body_str(body) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let val = match parse_json(text) {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    let Some(enabled) = val.get("enabled").and_then(|x| x.as_bool()) else {
        return HttpResponse::json_err(400, "'enabled' boolean field is required");
    };
    if let Err(e) = win32::set_autostart_enabled(enabled) {
        return HttpResponse::json_err(500, &e);
    }
    state.bump_state_version();
    state.notify_tray_refresh();
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("ok", JsonValue::Bool(true)),
            ("autostart", JsonValue::Bool(win32::get_autostart_enabled())),
        ]),
    )
}

fn extract_window_dim(val: &JsonValue, field: &str) -> Result<f64, HttpResponse> {
    let Some(num) = val.get(field).and_then(|v| v.as_f64()) else {
        return Err(HttpResponse::json_err(
            400,
            &format!("'{}' numeric field is required", field),
        ));
    };
    if !num.is_finite() || num <= 100.0 || num > 16000.0 {
        return Err(HttpResponse::json_err(
            400,
            &format!("'{}' value is out of allowed range (100 < v <= 16000)", field),
        ));
    }
    Ok(num)
}

fn handle_window_fit(body: &[u8]) -> HttpResponse {
    let text = match parse_body_str(body) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let val = match parse_json(text) {
        Ok(v) => v,
        Err(e) => return HttpResponse::json_err(400, &e),
    };
    let content_w = match extract_window_dim(&val, "content_width") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let content_h = match extract_window_dim(&val, "content_height") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let inner_w = match extract_window_dim(&val, "inner_width") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let inner_h = match extract_window_dim(&val, "inner_height") {
        Ok(v) => v,
        Err(r) => return r,
    };

    match win32::fit_app_window(content_w, content_h, inner_w, inner_h) {
        Ok(res) => HttpResponse::json(
            200,
            &JsonValue::object(vec![
                ("ok", JsonValue::Bool(true)),
                ("applied", JsonValue::Bool(true)),
                ("outer_width", JsonValue::Number(res.outer_width as f64)),
                ("outer_height", JsonValue::Number(res.outer_height as f64)),
                ("client_width", JsonValue::Number(res.client_width as f64)),
                ("client_height", JsonValue::Number(res.client_height as f64)),
                ("scale_ratio", JsonValue::Number(res.scale_ratio)),
            ]),
        ),
        Err(reason) => HttpResponse::json(
            200,
            &JsonValue::object(vec![
                ("ok", JsonValue::Bool(false)),
                ("applied", JsonValue::Bool(false)),
                ("reason", JsonValue::String(reason)),
            ]),
        ),
    }
}

struct Mi02OpGuard<'a>(&'a AtomicBool);

impl Drop for Mi02OpGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct Mi02IoPauseGuard<'a>(&'a AppState);

impl<'a> Mi02IoPauseGuard<'a> {
    fn enter(state: &'a AppState) -> Self {
        state.set_mi02_io_paused(true);
        for _ in 0..25 {
            if !state.is_mi02_winusb_active() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        Self(state)
    }
}

impl Drop for Mi02IoPauseGuard<'_> {
    fn drop(&mut self) {
        self.0.set_mi02_io_paused(false);
    }
}

fn handle_mi02_driver_action(state: &AppState, install_winusb: bool) -> HttpResponse {
    let lang = state.config.read().unwrap().language.clone();
    if state
        .mi02_op_in_progress
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return HttpResponse::json_err(409, i18n::tr(&lang, "apiMi02Busy"));
    }
    let _guard = Mi02OpGuard(&state.mi02_op_in_progress);
    let was_active = state.is_mi02_winusb_active();

    let outcome = {
        let _pause_guard = Mi02IoPauseGuard::enter(state);
        winusb_mi02::run_elevated_mi02_cli(install_winusb)
    };

    match outcome {
        ElevatedCliOutcome::Cancelled => {
            if was_active {
                for _ in 0..15 {
                    if state.is_mi02_winusb_active() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            }
            state.refresh_mi02_presence();
            let msg = i18n::tr(&lang, "toastMi02UacCancelled").to_string();
            HttpResponse::json(
                200,
                &JsonValue::object(vec![
                    ("ok", JsonValue::Bool(false)),
                    ("cancelled", JsonValue::Bool(true)),
                    (
                        "mi02_winusb_active",
                        JsonValue::Bool(state.is_mi02_winusb_active()),
                    ),
                    (
                        "mi02_isolation_state",
                        JsonValue::String(state.mi02_isolation_state().to_string()),
                    ),
                    ("message", JsonValue::String(msg)),
                ]),
            )
        }
        ElevatedCliOutcome::Failed(err) => {
            if was_active {
                for _ in 0..15 {
                    if state.is_mi02_winusb_active() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            }
            state.refresh_mi02_presence();
            let msg = i18n::localize_mi02_error(&lang, &err);
            HttpResponse::json_err(500, &msg)
        }
        ElevatedCliOutcome::Succeeded(msg) => {
            state.notify_winusb_rescan();
            for _ in 0..20 {
                if state.is_mi02_winusb_active() == install_winusb {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            state.refresh_devices();
            state.bump_state_version();
            let localized_msg = i18n::localize_mi02_success(&lang, install_winusb, &msg);
            HttpResponse::json(
                200,
                &JsonValue::object(vec![
                    ("ok", JsonValue::Bool(true)),
                    ("cancelled", JsonValue::Bool(false)),
                    (
                        "mi02_winusb_active",
                        JsonValue::Bool(state.is_mi02_winusb_active()),
                    ),
                    (
                        "mi02_isolation_state",
                        JsonValue::String(state.mi02_isolation_state().to_string()),
                    ),
                    ("message", JsonValue::String(localized_msg)),
                ]),
            )
        }
    }
}

fn handle_get_devices(state: &AppState) -> HttpResponse {
    state.refresh_devices();
    let devices = state.devices.read().unwrap().clone();
    let mi02_active = state.is_mi02_winusb_active();
    let mi02_path = state.mi02_winusb_path.read().unwrap().clone();

    let mut arr: Vec<JsonValue> = Vec::with_capacity(devices.len() + 1);
    let mut target_count = devices.iter().filter(|d| d.is_target).count();

    if mi02_active {
        if let Some(ref wpath) = mi02_path {
            target_count += 1;
            let vp_str = extract_vid_pid_from_path(wpath).map(|vp| vp.format_colon());
            arr.push(JsonValue::object(vec![
                ("handle", JsonValue::Number(0.0)),
                (
                    "device_type",
                    JsonValue::String("Keyboard (WinUSB)".to_string()),
                ),
                ("path", JsonValue::String(wpath.clone())),
                (
                    "vid_pid",
                    match vp_str {
                        Some(s) => JsonValue::String(s),
                        None => JsonValue::Null,
                    },
                ),
                ("transport", JsonValue::String("USB".to_string())),
                ("interface_hint", JsonValue::String("MI_02".to_string())),
                ("usage_page", JsonValue::String("0x01".to_string())),
                ("usage", JsonValue::String("0x06".to_string())),
                ("is_target", JsonValue::Bool(true)),
                ("winusb_direct", JsonValue::Bool(true)),
            ]));
        }
    }

    for d in &devices {
        arr.push(JsonValue::object(vec![
            ("handle", JsonValue::Number(d.handle as f64)),
            ("device_type", JsonValue::String(d.device_type.to_string())),
            ("path", JsonValue::String(d.path.clone())),
            (
                "vid_pid",
                match d.vid_pid {
                    Some(vp) => JsonValue::String(vp.format_colon()),
                    None => JsonValue::Null,
                },
            ),
            ("transport", JsonValue::String(d.transport.to_string())),
            (
                "interface_hint",
                JsonValue::String(d.interface_hint.clone()),
            ),
            (
                "usage_page",
                match d.usage_page {
                    Some(up) => JsonValue::String(format!("0x{:02X}", up)),
                    None => JsonValue::Null,
                },
            ),
            (
                "usage",
                match d.usage {
                    Some(u) => JsonValue::String(format!("0x{:02X}", u)),
                    None => JsonValue::Null,
                },
            ),
            ("is_target", JsonValue::Bool(d.is_target)),
            ("winusb_direct", JsonValue::Bool(false)),
        ]));
    }

    let total_count = arr.len();
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("target_count", JsonValue::Number(target_count as f64)),
            ("total_count", JsonValue::Number(total_count as f64)),
            ("mi02_winusb_active", JsonValue::Bool(mi02_active)),
            (
                "mi02_isolation_state",
                JsonValue::String(state.mi02_isolation_state().to_string()),
            ),
            ("devices", JsonValue::Array(arr)),
        ]),
    )
}

/// `--self-test` 및 단위 테스트용 단순 루프백 HTTP 요청 헬퍼.
pub fn loopback_http_call(
    port: u16,
    method: &str,
    path_and_query: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> Result<(u16, String), String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| format!("Loopback HTTP connect failed: {}", e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let body_bytes = body.unwrap_or("").as_bytes();
    let mut req = format!(
        "{} {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n",
        method, path_and_query, port
    );
    if let Some(tok) = token {
        req.push_str(&format!("X-Auth-Token: {}\r\n", tok));
    }
    if body.is_some() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
    }
    req.push_str("\r\n");

    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("HTTP request send failed: {}", e))?;
    if !body_bytes.is_empty() {
        stream
            .write_all(body_bytes)
            .map_err(|e| format!("HTTP body send failed: {}", e))?;
    }
    stream.flush().ok();

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("HTTP response receive failed: {}", e))?;
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, resp_body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "Malformed HTTP response".to_string())?;
    let status_line = head.lines().next().unwrap_or("");
    let code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| format!("Failed to parse status code: '{}'", status_line))?;

    Ok((code, resp_body.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn http_server_auth_and_config_hotreload() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "test_secret_token_12345".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        // 1. 토큰 없으면 401
        let (code, _) = loopback_http_call(port, "GET", "/api/status", None, None).unwrap();
        assert_eq!(code, 401);

        // 2. 토큰 인증 GET /api/status
        let (code, body) =
            loopback_http_call(port, "GET", "/api/status", Some("test_secret_token_12345"), None)
                .unwrap();
        assert_eq!(code, 200);
        let st = parse_json(&body).unwrap();
        assert_eq!(
            st.get("active_profile").and_then(|v| v.as_str()),
            Some("Default")
        );

        // 3. 잘못된 Host 헤더 차단 검증 (route_request 직접 테스트)
        let bad_host_req = HttpRequest {
            method: "GET".to_string(),
            path: "/api/status".to_string(),
            query: String::new(),
            headers: vec![
                ("host".to_string(), "evil.example.com:80".to_string()),
                (
                    "x-auth-token".to_string(),
                    "test_secret_token_12345".to_string(),
                ),
            ],
            body: Vec::new(),
        };
        assert_eq!(route_request(&bad_host_req, &state).status_code, 403);

        // 4. POST /api/config 매핑 적용 -> 원본 복구
        let mapped_json = r#"{
            "version": 1,
            "active_profile": "Default",
            "target_devices": [{"vid_pid": "1915:1025", "label": "G10S"}],
            "profiles": [{
                "name": "Default",
                "mappings": {
                    "consumer_mic": { "type": "shortcut", "modifiers": ["ctrl"], "key": "F13" },
                    "key_del": { "type": "block" }
                }
            }]
        }"#;
        let (code, _) = loopback_http_call(
            port,
            "POST",
            "/api/config",
            Some("test_secret_token_12345"),
            Some(mapped_json),
        )
        .unwrap();
        assert_eq!(code, 200);
        assert!(state.hook_mask.contains_vk(0x08));
        assert!(state.hook_mask.contains_vk(0x2E));

        // 원본 유지로 복구
        let default_json = Config::default().to_json_pretty();
        let (code, _) = loopback_http_call(
            port,
            "POST",
            "/api/config",
            Some("test_secret_token_12345"),
            Some(&default_json),
        )
        .unwrap();
        assert_eq!(code, 200);
        assert!(!state.hook_mask.contains_vk(0x08));
        assert!(!state.hook_mask.contains_vk(0x2E));

        // ?t= 쿼리 파라미터 인증 및 /api/test_action 검증
        let (code, _) = loopback_http_call(
            port,
            "GET",
            "/api/status?t=test_secret_token_12345",
            None,
            None,
        )
        .unwrap();
        assert_eq!(code, 200);

        let (code, body) = loopback_http_call(
            port,
            "POST",
            "/api/test_action",
            Some("test_secret_token_12345"),
            Some(r#"{"type":"passthrough"}"#),
        )
        .unwrap();
        assert_eq!(code, 200);
        assert!(body.contains(r#""executed":false"#));

        srv.stop();
    }

    #[test]
    fn long_poll_wakes_immediately_on_new_event() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "lp_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        let st2 = Arc::clone(&state);
        let producer = thread::spawn(move || {
            thread::sleep(Duration::from_millis(25));
            st2.record_event(crate::state::MonitorEventEntry {
                seq: 0,
                timestamp: "00:00:00.000".to_string(),
                channel: "Consumer".to_string(),
                raw_code: "0x00CF".to_string(),
                button_key: Some("consumer_mic".to_string()),
                button_label: Some("마이크".to_string()),
                is_target: true,
                trigger: None,
                applied_action: "버튼 감지됨".to_string(),
            });
        });

        let t0 = std::time::Instant::now();
        let (code, body) = loopback_http_call(
            port,
            "GET",
            "/api/events?since=0&det_since=0&wait=4000",
            Some("lp_tok"),
            None,
        )
        .unwrap();
        let elapsed = t0.elapsed();
        producer.join().unwrap();

        assert_eq!(code, 200);
        assert!(
            elapsed < Duration::from_millis(1500),
            "long poll took too long: {:?}",
            elapsed
        );
        assert!(body.contains("consumer_mic"));
        srv.stop();
    }

    #[test]
    fn http_api_language_switch_and_validation() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "lang_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        // 1. 초기 language는 "en"
        let (code, body) =
            loopback_http_call(port, "GET", "/api/status", Some("lang_tok"), None).unwrap();
        assert_eq!(code, 200);
        let st = parse_json(&body).unwrap();
        assert_eq!(st.get("language").and_then(|v| v.as_str()), Some("en"));
        let ver_before = state.state_version.load(Ordering::Acquire);

        let (cfg_code, cfg_body) =
            loopback_http_call(port, "GET", "/api/config", Some("lang_tok"), None).unwrap();
        assert_eq!(cfg_code, 200);
        assert_eq!(
            parse_json(&cfg_body)
                .unwrap()
                .get("language")
                .and_then(|v| v.as_str()),
            Some("en")
        );

        // 2. 매핑 포함 상태로 POST /api/config -> "ko" 전환, 매핑 보존 + state_version 증가 확인
        let ko_payload = r#"{
            "version": 1,
            "language": "ko",
            "active_profile": "Default",
            "target_devices": [{"vid_pid": "1915:1025", "label": "G10S"}],
            "profiles": [{
                "name": "Default",
                "mappings": {
                    "consumer_mic": { "type": "shortcut", "modifiers": ["ctrl", "shift"], "key": "M" }
                }
            }]
        }"#;
        let (post_code, _) = loopback_http_call(
            port,
            "POST",
            "/api/config",
            Some("lang_tok"),
            Some(ko_payload),
        )
        .unwrap();
        assert_eq!(post_code, 200);
        assert!(state.state_version.load(Ordering::Acquire) > ver_before);
        assert_eq!(state.config.read().unwrap().language, "ko");
        assert_eq!(state.config.read().unwrap().active_mappings_map().len(), 1);

        let (st2_code, st2_body) =
            loopback_http_call(port, "GET", "/api/status", Some("lang_tok"), None).unwrap();
        assert_eq!(st2_code, 200);
        assert_eq!(
            parse_json(&st2_body)
                .unwrap()
                .get("language")
                .and_then(|v| v.as_str()),
            Some("ko")
        );

        let (ev_code, ev_body) = loopback_http_call(
            port,
            "GET",
            "/api/events?since=0&det_since=0&wait=0",
            Some("lang_tok"),
            None,
        )
        .unwrap();
        assert_eq!(ev_code, 200);
        assert_eq!(
            parse_json(&ev_body)
                .unwrap()
                .get("language")
                .and_then(|v| v.as_str()),
            Some("ko")
        );

        // 3. 잘못된 language 값은 400 거부 & 기존 상태("ko") 보존
        let bad_payload = r#"{
            "version": 1,
            "language": "invalid",
            "active_profile": "Default",
            "target_devices": [{"vid_pid": "1915:1025", "label": "G10S"}],
            "profiles": [{"name": "Default", "mappings": {}}]
        }"#;
        let (bad_code, _) = loopback_http_call(
            port,
            "POST",
            "/api/config",
            Some("lang_tok"),
            Some(bad_payload),
        )
        .unwrap();
        assert_eq!(bad_code, 400);
        assert_eq!(state.config.read().unwrap().language, "ko");
        assert_eq!(state.config.read().unwrap().active_mappings_map().len(), 1);

        srv.stop();
    }

    #[test]
    fn remote_image_asset_requires_auth_and_returns_png() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "img_secret_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        let (unauth_code, _) =
            loopback_http_call(port, "GET", "/assets/g10s-pro-bt.png", None, None).unwrap();
        assert_eq!(unauth_code, 401);

        let auth_req = HttpRequest {
            method: "GET".to_string(),
            path: "/assets/g10s-pro-bt.png".to_string(),
            query: "t=img_secret_tok".to_string(),
            headers: vec![("host".to_string(), format!("127.0.0.1:{}", port))],
            body: Vec::new(),
        };
        let resp = route_request(&auth_req, &state);
        assert_eq!(resp.status_code, 200);
        assert_eq!(resp.content_type, "image/png");
        assert!(resp
            .body
            .starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]));
        assert_eq!(resp.body.len(), REMOTE_IMG_PNG.len());

        srv.stop();
    }

    #[test]
    fn window_fit_requires_auth_and_validates_payload() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "fit_secret_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        let valid_body =
            r#"{"content_width":1148,"content_height":676,"inner_width":1148,"inner_height":860}"#;

        // 1. 미인증 및 오인증 요청은 401 차단
        let (unauth_code, _) =
            loopback_http_call(port, "POST", "/api/window/fit", None, Some(valid_body)).unwrap();
        assert_eq!(unauth_code, 401);

        let (wrong_code, _) = loopback_http_call(
            port,
            "POST",
            "/api/window/fit",
            Some("wrong_tok"),
            Some(valid_body),
        )
        .unwrap();
        assert_eq!(wrong_code, 401);

        // 2. 잘못된 JSON / 누락 필드 / 비정상 범위는 400 거부
        for bad_body in [
            "{",
            r#"{"content_width":1148,"content_height":676,"inner_width":1148}"#,
            r#"{"content_width":"1148","content_height":676,"inner_width":1148,"inner_height":860}"#,
            r#"{"content_width":true,"content_height":676,"inner_width":1148,"inner_height":860}"#,
            r#"{"content_width":0,"content_height":676,"inner_width":1148,"inner_height":860}"#,
            r#"{"content_width":100,"content_height":676,"inner_width":1148,"inner_height":860}"#,
            r#"{"content_width":1148,"content_height":-50,"inner_width":1148,"inner_height":860}"#,
            r#"{"content_width":1148,"content_height":676,"inner_width":1148,"inner_height":20000}"#,
        ] {
            let (code, _) = loopback_http_call(
                port,
                "POST",
                "/api/window/fit",
                Some("fit_secret_tok"),
                Some(bad_body),
            )
            .unwrap();
            assert_eq!(code, 400, "expected 400 for payload: {}", bad_body);
        }

        // 3. 정상 인증 요청은 200 JSON 응답 반환 (창 유무 무관 서버 크래시 없음)
        let (ok_code, ok_body) = loopback_http_call(
            port,
            "POST",
            "/api/window/fit",
            Some("fit_secret_tok"),
            Some(valid_body),
        )
        .unwrap();
        assert_eq!(ok_code, 200);
        let parsed = parse_json(&ok_body).unwrap();
        assert!(parsed.get("ok").and_then(|v| v.as_bool()).is_some());

        srv.stop();
    }

    #[test]
    fn ui_html_contains_stable_tab_layout_guards() {
        // v0.4.4 탭 전환 레이아웃/스크롤/오버플로 방지 가드 검증
        for needle in [
            "color-scheme: dark;",
            "scrollbar-gutter: stable;",
            "min-height: 100vh;",
            "background-attachment: fixed;",
            "grid-template-columns: 432px minmax(0, 1fr);",
            ".grid-profiles {",
            "grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);",
            ".monitor-stack {",
            ".monitor-devices-wrap {",
            ".monitor-events-wrap {",
            "#topProfileSelect {",
            "max-width: 142px;",
            "overflow-wrap: anywhere;",
        ] {
            assert!(
                UI_HTML.contains(needle),
                "UI_HTML missing layout guard: {}",
                needle
            );
        }

        // v0.4.2 / v0.4.3 / v0.5.0 핵심 기능 및 17개 핫스팟(미지원 2 + 매핑 가능 15) 보존 검증
        assert!(UI_HTML.contains("fitAppWindowOnce"));
        assert!(UI_HTML.contains("cycleTab"));
        assert!(UI_HTML.contains("Ctrl+1"));
        assert!(UI_HTML.contains("triggerSegment"));
        assert!(UI_HTML.contains("inputDoublePressMs"));
        assert!(UI_HTML.contains("inputLongPressMs"));
        assert_eq!(UI_HTML.matches("class=\"remote-hotspot").count(), 17);

        // v0.5.1 UI 정리 가드: KO/EN 동일 컨트롤 줄높이, 트리거 색 토큰, 같은 행 단축키 팝오버
        for needle in [
            "input, select, textarea, button { font-family: inherit; line-height: 1.2; }",
            "--trig-single:",
            "--trig-double:",
            "--trig-long:",
            ".tabs-row {",
            "id=\"kbdHelpPop\"",
            "kbdHelpList",
            "formatCombinedButtonSummaryHtml",
            "grid-template-columns: repeat(3, minmax(0, 1fr));",
        ] {
            assert!(
                UI_HTML.contains(needle),
                "UI_HTML missing v0.5.1 guard: {}",
                needle
            );
        }
        assert_eq!(UI_HTML.matches("<nav class=\"tabs\">").count(), 1);

        // v0.5.2 프로필 원본 선택 복사 / 행 1클릭 복제 / 트리거 유지 / 롱프레스 숨김 / 컨텍스트 메뉴 가드
        for needle in [
            "id=\"newProfileSourceSelect\"",
            "/api/profile/clone",
            "data-clone",
            "generateUniqueCopyName",
            "NO_LONG_PRESS_BUTTONS",
            "isLongPressSupported",
            ".trigger-seg.two-col",
            ".trigger-seg-btn[hidden]",
            "id=\"btnContextMenu\"",
            "openBtnContextMenu",
            "closeBtnContextMenu",
            ".ctx-menu[hidden]",
        ] {
            assert!(
                UI_HTML.contains(needle),
                "UI_HTML missing v0.5.2 guard: {}",
                needle
            );
        }

        // v0.6.0 MI_02 WinUSB 단독 격리 UI / API / 상태 가드
        for needle in [
            "id=\"mi02IsolationBar\"",
            "id=\"mi02IsoBadge\"",
            "id=\"btnMi02InstallWinUsb\"",
            "id=\"btnMi02RestoreHid\"",
            "linkGotoWinUsb",
            ".editor-note.isolated",
            "/api/mi02/install_winusb",
            "/api/mi02/restore_hid",
            "badgeWinUsbDirect",
            "/assets/app-icon-256.png?t=__G10S_TOKEN__",
            "/assets/app-icon-64.png?t=__G10S_TOKEN__",
            "/assets/app-icon.ico?t=__G10S_TOKEN__",
        ] {
            assert!(
                UI_HTML.contains(needle),
                "UI_HTML missing v0.6.0 guard: {}",
                needle
            );
        }

        // v0.7.0 10개 언어 확장형 i18n · 오르카 스타일 드롭다운 · 다중 문자셋 폰트 스택 · FOUC 방지 인라인 주입 가드
        for needle in [
            "id=\"langDropdown\"",
            "id=\"btnLangDropdown\"",
            "id=\"langDropdownMenu\"",
            "id=\"langMenuList\"",
            "aria-haspopup=\"listbox\"",
            "__G10S_HTML_LANG__",
            "__G10S_DOC_TITLE__",
            "__G10S_INITIAL_LANG__",
            "__G10S_INITIAL_LOCALE__",
            "__G10S_EN_LOCALE__",
            "__G10S_SUPPORTED_LANGS__",
            "/api/locale?lang=",
            "Segoe UI Variable Text",
            "Yu Gothic UI",
            "Microsoft YaHei UI",
            "Microsoft JhengHei UI",
        ] {
            assert!(
                UI_HTML.contains(needle),
                "UI_HTML missing v0.7.0 guard: {}",
                needle
            );
        }
        assert!(!UI_HTML.contains("btnLangKo"));
        assert!(!UI_HTML.contains("btnLangEn"));
        assert!(!UI_HTML.contains("currentLang === \"en\""));

        // v0.7.1 하드웨어 미지원 버튼 안내 펼침 시 무스크롤 레이아웃 가드
        for needle in [
            ".editor-static-note",
            ".editor-static-note .hint",
            "class=\"editor-static-note\"",
            "min-height: 56px;",
            ".right-col-stack:has(#unsupportedDetails[open])",
            ".right-col-stack:has(#unsupportedDetails[open]) .editor-card",
            ".right-col-stack:has(#unsupportedDetails[open]) #activeMappingsCard",
            ".right-col-stack:has(#unsupportedDetails[open]) .editor-area",
            ".right-col-stack:has(#unsupportedDetails[open]) .unsupported-details[open]",
            ".unsupported-item.highlight",
        ] {
            assert!(
                UI_HTML.contains(needle),
                "UI_HTML missing v0.7.1 guard: {}",
                needle
            );
        }
        assert!(!UI_HTML.contains("<div style=\"padding:8px 2px;\">"));

        // v0.8.0 고급 옵션 모드(간단/고급 UI 분리) 가드
        for needle in [
            ".advanced-only",
            "id=\"chkAdvancedMode\"",
            "id=\"lblAdvancedMode\"",
            ".tabs-row-right",
            "__G10S_BODY_CLASS__",
            "__G10S_INITIAL_ADVANCED__",
            "shortcutCurrentValue",
            "applyAdvancedModeUi",
            "requestFitWindow",
            "simpleSettingsCardTitle",
        ] {
            assert!(
                UI_HTML.contains(needle),
                "UI_HTML missing v0.8.0 guard: {}",
                needle
            );
        }

        // v0.8.1 기본 영어(en) 가드: 정적 HTML 프리하이드레이션 및 JS 폴백에 한국어 잔존 없음
        assert!(UI_HTML.contains("INITIAL_LANG || \"en\""));
        assert!(!UI_HTML.contains("|| \"ko\""));
        let html_before_script = UI_HTML.split("<script>").next().unwrap_or(UI_HTML);
        assert!(
            !html_before_script.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)),
            "UI_HTML static markup before <script> must not contain Korean Hangul (FOUC prevention)"
        );
    }

    #[test]
    fn http_api_multi_trigger_config_timing_and_test_action() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "mt_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        // 1. single=passthrough + double_press_mappings + 커스텀 타이밍 적용 시 훅 즉시 활성화
        let payload = r#"{
            "version": 1,
            "language": "ko",
            "active_profile": "기본",
            "double_press_ms": 310,
            "long_press_ms": 520,
            "target_devices": [{"vid_pid": "1915:1025", "label": "G10S"}],
            "profiles": [{
                "name": "기본",
                "mappings": {},
                "double_press_mappings": {
                    "key_menu": { "type": "shortcut", "modifiers": [], "key": "Enter" }
                },
                "long_press_mappings": {
                    "mouse_right": { "type": "block" }
                }
            }]
        }"#;
        let (code, body) = loopback_http_call(
            port,
            "POST",
            "/api/config",
            Some("mt_tok"),
            Some(payload),
        )
        .unwrap();
        assert_eq!(code, 200);
        let parsed = parse_json(&body).unwrap();
        let cfg_obj = parsed.get("config").unwrap();
        assert_eq!(cfg_obj.get("double_press_ms").and_then(|v| v.as_u64()), Some(310));
        assert_eq!(cfg_obj.get("long_press_ms").and_then(|v| v.as_u64()), Some(520));
        assert!(state.hook_mask.contains_vk(0x5D));
        assert!(state.hook_mask.contains_mouse(crate::correlator::HookMouseButton::Right));
        assert_eq!(state.timing_config().double_press_ms, 310);
        assert_eq!(state.timing_config().long_press_ms, 520);

        // /api/status 에도 타이밍과 다중 트리거 맵이 노출됨
        let (st_code, st_body) =
            loopback_http_call(port, "GET", "/api/status", Some("mt_tok"), None).unwrap();
        assert_eq!(st_code, 200);
        let st = parse_json(&st_body).unwrap();
        assert_eq!(st.get("double_press_ms").and_then(|v| v.as_u64()), Some(310));
        assert_eq!(st.get("long_press_ms").and_then(|v| v.as_u64()), Some(520));

        // 2. 타이밍 범위 이탈 시 400 거부 & 기존 유효 설정 유지
        let bad_timing = r#"{
            "version": 1,
            "active_profile": "기본",
            "double_press_ms": 100,
            "long_press_ms": 2000,
            "target_devices": [{"vid_pid": "1915:1025", "label": "G10S"}],
            "profiles": [{"name": "기본", "mappings": {}}]
        }"#;
        let (bad_code, _) = loopback_http_call(
            port,
            "POST",
            "/api/config",
            Some("mt_tok"),
            Some(bad_timing),
        )
        .unwrap();
        assert_eq!(bad_code, 400);
        assert_eq!(state.timing_config().double_press_ms, 310);

        // 3. /api/test_action 트리거 표기 및 잘못된 trigger 거부 검증
        let (ta_ok, ta_body) = loopback_http_call(
            port,
            "POST",
            "/api/test_action",
            Some("mt_tok"),
            Some(r#"{"trigger":"double","action":{"type":"passthrough"}}"#),
        )
        .unwrap();
        assert_eq!(ta_ok, 200);
        assert!(ta_body.contains(r#""executed":false"#));

        let (ta_bad, _) = loopback_http_call(
            port,
            "POST",
            "/api/test_action",
            Some("mt_tok"),
            Some(r#"{"trigger":"triple","action":{"type":"passthrough"}}"#),
        )
        .unwrap();
        assert_eq!(ta_bad, 400);

        srv.stop();
    }

    #[test]
    fn http_api_profile_clone_auth_validation_and_deep_copy() {
        use crate::buttons::ButtonId;
        let mut temp_dir = std::env::temp_dir();
        temp_dir.push(format!("g10s_http_clone_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        let cfg_path = temp_dir.join("config.json");

        let mut init_cfg = Config::default();
        init_cfg
            .active_profile_mut()
            .set_trigger_action(
                ButtonId::KeyMenu,
                TriggerKind::Single,
                Action::Shortcut {
                    modifiers: vec![crate::actions::Modifier::Ctrl],
                    key: "E".to_string(),
                },
            )
            .unwrap();
        init_cfg
            .active_profile_mut()
            .set_trigger_action(
                ButtonId::KeyMenu,
                TriggerKind::Double,
                Action::Shortcut {
                    modifiers: vec![],
                    key: "Enter".to_string(),
                },
            )
            .unwrap();
        init_cfg
            .active_profile_mut()
            .set_trigger_action(ButtonId::ConsumerOk, TriggerKind::Long, Action::Block)
            .unwrap();

        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            init_cfg,
            Some(cfg_path.clone()),
            "clone_secret_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        // 1. 미인증 및 오인증 401 차단
        let (unauth_code, _) = loopback_http_call(
            port,
            "POST",
            "/api/profile/clone",
            None,
            Some(r#"{"name":"NewProfile","source":"Default","activate":true}"#),
        )
        .unwrap();
        assert_eq!(unauth_code, 401);

        let (wrong_code, _) = loopback_http_call(
            port,
            "POST",
            "/api/profile/clone",
            Some("wrong_tok"),
            Some(r#"{"name":"NewProfile","source":"Default","activate":true}"#),
        )
        .unwrap();
        assert_eq!(wrong_code, 401);

        // 2. 잘못된 JSON / 필드 타입 / 중복 이름 / 없는 원본 400 거부 및 상태 무변경
        let ver_before = state.state_version.load(Ordering::Acquire);
        for bad_body in [
            "{",
            "[]",
            r#"{"source":"Default"}"#,
            r#"{"name":123,"source":"Default"}"#,
            r#"{"name":"   ","source":"Default"}"#,
            r#"{"name":"Default","source":null}"#,
            r#"{"name":"NewProfile","source":"MissingSource"}"#,
            r#"{"name":"NewProfile","source":123}"#,
            r#"{"name":"NewProfile","source":"Default","activate":"yes"}"#,
        ] {
            let (code, _) = loopback_http_call(
                port,
                "POST",
                "/api/profile/clone",
                Some("clone_secret_tok"),
                Some(bad_body),
            )
            .unwrap();
            assert_eq!(code, 400, "expected 400 for payload: {}", bad_body);
        }
        assert_eq!(state.config.read().unwrap().profiles.len(), 1);
        assert_eq!(state.config.read().unwrap().active_profile, "Default");
        assert_eq!(state.state_version.load(Ordering::Acquire), ver_before);

        // 3. source 생략 + activate=false -> 빈 프로필 생성, 활성 프로필 & hook_mask 유지
        let (empty_inact_code, empty_inact_body) = loopback_http_call(
            port,
            "POST",
            "/api/profile/clone",
            Some("clone_secret_tok"),
            Some(r#"{"name":"EmptyInactive","activate":false}"#),
        )
        .unwrap();
        assert_eq!(empty_inact_code, 200);
        let parsed_empty_inact = parse_json(&empty_inact_body).unwrap();
        assert_eq!(
            parsed_empty_inact.get("active_profile").and_then(|v| v.as_str()),
            Some("Default")
        );
        assert_eq!(state.config.read().unwrap().active_profile, "Default");
        assert!(state.hook_mask.contains_vk(0x5D));

        // 4. source="" + activate=true -> 빈 프로필 전환, hook_mask 해제, state_version 증가
        let ver_before_empty = state.state_version.load(Ordering::Acquire);
        let (empty_act_code, empty_act_body) = loopback_http_call(
            port,
            "POST",
            "/api/profile/clone",
            Some("clone_secret_tok"),
            Some(r#"{"name":"EmptyActive","source":"","activate":true}"#),
        )
        .unwrap();
        assert_eq!(empty_act_code, 200);
        let parsed_empty_act = parse_json(&empty_act_body).unwrap();
        assert_eq!(
            parsed_empty_act.get("active_profile").and_then(|v| v.as_str()),
            Some("EmptyActive")
        );
        assert!(!state.hook_mask.contains_vk(0x5D));
        assert!(state.state_version.load(Ordering::Acquire) > ver_before_empty);

        // 5. 원본 "Default" 깊은 복사 + activate=true -> 3종 트리거 복제, hook_mask 재활성, 디스크 저장 일치
        let (clone_code, clone_body) = loopback_http_call(
            port,
            "POST",
            "/api/profile/clone",
            Some("clone_secret_tok"),
            Some(r#"{"name":"ClonedTest","source":"Default","activate":true}"#),
        )
        .unwrap();
        assert_eq!(clone_code, 200);
        let parsed_clone = parse_json(&clone_body).unwrap();
        assert_eq!(
            parsed_clone.get("name").and_then(|v| v.as_str()),
            Some("ClonedTest")
        );
        assert_eq!(
            parsed_clone.get("source").and_then(|v| v.as_str()),
            Some("Default")
        );
        assert_eq!(
            parsed_clone.get("active_profile").and_then(|v| v.as_str()),
            Some("ClonedTest")
        );
        assert!(state.hook_mask.contains_vk(0x5D));

        {
            let cfg_guard = state.config.read().unwrap();
            let orig = cfg_guard.profiles.iter().find(|p| p.name == "Default").unwrap();
            let copy = cfg_guard.profiles.iter().find(|p| p.name == "ClonedTest").unwrap();
            assert_eq!(copy.mappings, orig.mappings);
            assert_eq!(copy.double_press_mappings, orig.double_press_mappings);
            assert_eq!(copy.long_press_mappings, orig.long_press_mappings);
        }

        // 디스크 atomic save 확인
        let (disk_cfg, disk_warn) = Config::load_or_default(&cfg_path).unwrap();
        assert!(disk_warn.is_none());
        assert_eq!(disk_cfg, *state.config.read().unwrap());

        // 6. 복제본 수정 후 원본 "Default" 불변 확인
        let mut modified_cfg = state.config.read().unwrap().clone();
        modified_cfg
            .active_profile_mut()
            .set_trigger_action(ButtonId::KeyMenu, TriggerKind::Single, Action::Passthrough)
            .unwrap();
        modified_cfg
            .active_profile_mut()
            .set_trigger_action(ButtonId::ConsumerOk, TriggerKind::Long, Action::Passthrough)
            .unwrap();
        let (save_code, _) = loopback_http_call(
            port,
            "POST",
            "/api/config",
            Some("clone_secret_tok"),
            Some(&modified_cfg.to_json_pretty()),
        )
        .unwrap();
        assert_eq!(save_code, 200);
        assert!(!state.active_triggers.read().unwrap().contains_key(&ButtonId::ConsumerOk));

        let final_cfg = state.config.read().unwrap();
        let orig_after = final_cfg.profiles.iter().find(|p| p.name == "Default").unwrap();
        assert_eq!(
            orig_after.get_trigger_action(ButtonId::KeyMenu, TriggerKind::Single),
            &Action::Shortcut {
                modifiers: vec![crate::actions::Modifier::Ctrl],
                key: "E".to_string(),
            }
        );
        assert_eq!(
            orig_after.get_trigger_action(ButtonId::KeyMenu, TriggerKind::Double),
            &Action::Shortcut {
                modifiers: vec![],
                key: "Enter".to_string(),
            }
        );
        assert_eq!(
            orig_after.get_trigger_action(ButtonId::ConsumerOk, TriggerKind::Long),
            &Action::Block
        );

        srv.stop();
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn mi02_endpoints_require_auth_and_status_reports_isolation_fields() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "mi02_secret_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        // 1. 미인증/오인증 /api/mi02/* 요청은 401 차단 (호스트 드라이버 변경 없이 인증 레이어만 검증)
        for endpoint in ["/api/mi02/install_winusb", "/api/mi02/restore_hid"] {
            let (unauth, _) = loopback_http_call(port, "POST", endpoint, None, Some("{}")).unwrap();
            assert_eq!(unauth, 401, "expected 401 for unauth {}", endpoint);

            let (wrong, _) =
                loopback_http_call(port, "POST", endpoint, Some("wrong_tok"), Some("{}")).unwrap();
            assert_eq!(wrong, 401, "expected 401 for wrong token {}", endpoint);

            let bad_host_req = HttpRequest {
                method: "POST".to_string(),
                path: endpoint.to_string(),
                query: String::new(),
                headers: vec![
                    ("host".to_string(), "evil.example.com:80".to_string()),
                    ("x-auth-token".to_string(), "mi02_secret_tok".to_string()),
                ],
                body: b"{}".to_vec(),
            };
            assert_eq!(route_request(&bad_host_req, &state).status_code, 403);
        }

        // 2. /api/status, /api/events, /api/devices 의 mi02_winusb_active / winusb_direct 반영 검증
        let (_, st_off) =
            loopback_http_call(port, "GET", "/api/status", Some("mi02_secret_tok"), None).unwrap();
        let st_off_json = parse_json(&st_off).unwrap();
        assert_eq!(
            st_off_json
                .get("mi02_winusb_active")
                .and_then(|v| v.as_bool()),
            Some(false)
        );
        let base_target_cnt = st_off_json
            .get("target_device_count")
            .and_then(|v| v.as_u64())
            .unwrap();

        state.set_mi02_winusb_active(
            true,
            Some(r"\\?\usb#vid_1915&pid_1025&mi_02#test#{8b4c6d2e-4a31-4f7a-9e12-473130530002}".to_string()),
        );
        let (_, st_on) =
            loopback_http_call(port, "GET", "/api/status", Some("mi02_secret_tok"), None).unwrap();
        let st_on_json = parse_json(&st_on).unwrap();
        assert_eq!(
            st_on_json
                .get("mi02_winusb_active")
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(
            st_on_json
                .get("mi02_isolation_state")
                .and_then(|v| v.as_str()),
            Some("winusb_active")
        );
        assert_eq!(
            st_on_json
                .get("target_device_count")
                .and_then(|v| v.as_u64()),
            Some(base_target_cnt + 1)
        );

        let (_, ev_on) = loopback_http_call(
            port,
            "GET",
            "/api/events?since=0&det_since=0&wait=0",
            Some("mi02_secret_tok"),
            None,
        )
        .unwrap();
        let ev_on_json = parse_json(&ev_on).unwrap();
        assert_eq!(
            ev_on_json
                .get("mi02_winusb_active")
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(
            ev_on_json
                .get("mi02_isolation_state")
                .and_then(|v| v.as_str()),
            Some("winusb_active")
        );

        let (_, dev_on) =
            loopback_http_call(port, "GET", "/api/devices", Some("mi02_secret_tok"), None)
                .unwrap();
        let dev_on_json = parse_json(&dev_on).unwrap();
        assert_eq!(
            dev_on_json
                .get("mi02_winusb_active")
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        let dev_arr = dev_on_json.get("devices").and_then(|v| v.as_array()).unwrap();
        assert!(dev_arr.iter().any(|d| {
            d.get("winusb_direct").and_then(|v| v.as_bool()) == Some(true)
                && d.get("interface_hint").and_then(|v| v.as_str()) == Some("MI_02")
                && d.get("device_type").and_then(|v| v.as_str()) == Some("Keyboard (WinUSB)")
        }));

        srv.stop();
    }

    #[test]
    fn app_icon_assets_require_auth_and_return_valid_png_and_ico() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "icon_secret_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        for path in [
            "/assets/app-icon-256.png",
            "/assets/app-icon-64.png",
            "/assets/app-icon.ico",
        ] {
            let (unauth, _) = loopback_http_call(port, "GET", path, None, None).unwrap();
            assert_eq!(unauth, 401, "expected 401 for {}", path);

            let (wrong, _) =
                loopback_http_call(port, "GET", path, Some("bad_tok"), None).unwrap();
            assert_eq!(wrong, 401, "expected 401 for wrong token {}", path);

            let bad_host_req = HttpRequest {
                method: "GET".to_string(),
                path: path.to_string(),
                query: "t=icon_secret_tok".to_string(),
                headers: vec![("host".to_string(), "evil.example.com:80".to_string())],
                body: Vec::new(),
            };
            assert_eq!(route_request(&bad_host_req, &state).status_code, 403);
        }

        let check_ok = |path: &str| {
            let req = HttpRequest {
                method: "GET".to_string(),
                path: path.to_string(),
                query: "t=icon_secret_tok".to_string(),
                headers: vec![("host".to_string(), format!("127.0.0.1:{}", port))],
                body: Vec::new(),
            };
            route_request(&req, &state)
        };

        let r256 = check_ok("/assets/app-icon-256.png");
        assert_eq!(r256.status_code, 200);
        assert_eq!(r256.content_type, "image/png");
        assert!(r256.body.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(u32::from_be_bytes(r256.body[16..20].try_into().unwrap()), 256);
        assert_eq!(u32::from_be_bytes(r256.body[20..24].try_into().unwrap()), 256);

        let r64 = check_ok("/assets/app-icon-64.png");
        assert_eq!(r64.status_code, 200);
        assert_eq!(r64.content_type, "image/png");
        assert!(r64.body.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(u32::from_be_bytes(r64.body[16..20].try_into().unwrap()), 64);
        assert_eq!(u32::from_be_bytes(r64.body[20..24].try_into().unwrap()), 64);

        let rico = check_ok("/assets/app-icon.ico");
        assert_eq!(rico.status_code, 200);
        assert_eq!(rico.content_type, "image/x-icon");
        assert_eq!(&rico.body[0..4], &[0, 0, 1, 0]);
        assert_eq!(u16::from_le_bytes([rico.body[4], rico.body[5]]), 7);

        srv.stop();
    }

    #[test]
    fn http_api_locale_endpoint_auth_and_all_10_languages() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "loc_secret_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        // 1. 인증 실패 (토큰 없음 / 오토큰 -> 401)
        let (unauth, _) =
            loopback_http_call(port, "GET", "/api/locale?lang=ja", None, None).unwrap();
        assert_eq!(unauth, 401);
        let (wrong_tok, _) =
            loopback_http_call(port, "GET", "/api/locale?lang=ja", Some("bad_tok"), None).unwrap();
        assert_eq!(wrong_tok, 401);

        // 2. Host 검증 -> 403
        let bad_host = HttpRequest {
            method: "GET".to_string(),
            path: "/api/locale".to_string(),
            query: "lang=ja&t=loc_secret_tok".to_string(),
            headers: vec![("host".to_string(), "evil.example:80".to_string())],
            body: Vec::new(),
        };
        assert_eq!(route_request(&bad_host, &state).status_code, 403);

        // 3. 잘못된/누락 lang -> 400
        for bad_q in [
            "/api/locale",
            "/api/locale?lang=",
            "/api/locale?lang=jp",
            "/api/locale?lang=invalid",
        ] {
            let (code, _) =
                loopback_http_call(port, "GET", bad_q, Some("loc_secret_tok"), None).unwrap();
            assert_eq!(code, 400, "expected 400 for {}", bad_q);
        }

        // 4. 10개 공식 언어 및 지역 별칭 -> 200 + language/meta/locale 검증
        for meta in crate::i18n::SUPPORTED_LANGUAGES {
            let path = format!("/api/locale?lang={}", meta.code);
            let (code, body) =
                loopback_http_call(port, "GET", &path, Some("loc_secret_tok"), None).unwrap();
            assert_eq!(code, 200, "expected 200 for {}", meta.code);
            let parsed = parse_json(&body).unwrap();
            assert_eq!(parsed.get("ok").and_then(|v| v.as_bool()), Some(true));
            assert_eq!(
                parsed.get("language").and_then(|v| v.as_str()),
                Some(meta.code)
            );
            assert_eq!(
                parsed
                    .get("meta")
                    .and_then(|m| m.get("native_name"))
                    .and_then(|v| v.as_str()),
                Some(meta.native_name)
            );
            assert!(
                parsed
                    .get("locale")
                    .and_then(|l| l.get("documentTitle"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.starts_with("G10S Remapper — "))
                    .unwrap_or(false),
                "locale {} missing G10S Remapper documentTitle prefix",
                meta.code
            );
        }

        for (alias, canonical) in [
            ("zh-Hans", "zh-CN"),
            ("zh-Hant", "zh-TW"),
            ("pt", "pt-BR"),
            ("ko_KR", "ko"),
        ] {
            let path = format!("/api/locale?lang={}", alias);
            let (code, body) =
                loopback_http_call(port, "GET", &path, Some("loc_secret_tok"), None).unwrap();
            assert_eq!(code, 200);
            let parsed = parse_json(&body).unwrap();
            assert_eq!(
                parsed.get("language").and_then(|v| v.as_str()),
                Some(canonical)
            );
        }

        srv.stop();
    }

    #[test]
    fn http_api_status_exposes_10_supported_languages() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "st_lang_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        let (code, body) =
            loopback_http_call(port, "GET", "/api/status", Some("st_lang_tok"), None).unwrap();
        assert_eq!(code, 200);
        let parsed = parse_json(&body).unwrap();
        let langs = parsed
            .get("supported_languages")
            .and_then(|v| v.as_array())
            .expect("supported_languages array missing in /api/status");
        let codes: Vec<&str> = langs
            .iter()
            .filter_map(|item| item.get("code").and_then(|v| v.as_str()))
            .collect();
        assert_eq!(
            codes,
            vec![
                "en", "ko", "ja", "zh-CN", "zh-TW", "es", "de", "fr", "pt-BR", "ru"
            ]
        );

        srv.stop();
    }

    #[test]
    fn html_root_injects_initial_locale_without_placeholders_across_languages() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "ssr_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        // Fresh default launch must render English SSR with zero Hangul before <script>
        let fresh_req = HttpRequest {
            method: "GET".to_string(),
            path: "/".to_string(),
            query: "t=ssr_tok".to_string(),
            headers: vec![("host".to_string(), format!("127.0.0.1:{}", port))],
            body: Vec::new(),
        };
        let fresh_resp = route_request(&fresh_req, &state);
        assert_eq!(fresh_resp.status_code, 200);
        let fresh_html = String::from_utf8(fresh_resp.body).unwrap();
        assert!(fresh_html.contains("<html lang=\"en\">"));
        assert!(fresh_html.contains("<title>G10S Remapper — Remote Button Remapper</title>"));
        assert!(fresh_html.contains("const INITIAL_LANG = \"en\";"));
        assert!(fresh_html.contains("const INITIAL_ADVANCED = false;"));
        let fresh_before_script = fresh_html.split("<script>").next().unwrap_or(&fresh_html);
        assert!(
            !fresh_before_script.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)),
            "fresh default SSR HTML before <script> leaked Korean Hangul"
        );

        for code in ["en", "ko", "ja", "zh-CN", "ru"] {
            {
                let mut cfg = state.config.write().unwrap();
                cfg.language = code.to_string();
            }
            let req = HttpRequest {
                method: "GET".to_string(),
                path: "/".to_string(),
                query: "t=ssr_tok".to_string(),
                headers: vec![("host".to_string(), format!("127.0.0.1:{}", port))],
                body: Vec::new(),
            };
            let resp = route_request(&req, &state);
            assert_eq!(resp.status_code, 200);
            let html = String::from_utf8(resp.body).unwrap();
            let expected_lang_attr = format!("<html lang=\"{}\">", code);
            assert!(
                html.contains(&expected_lang_attr),
                "missing {} for {}",
                expected_lang_attr,
                code
            );
            assert!(
                html.contains("<title>G10S Remapper — "),
                "missing G10S Remapper title prefix for {}",
                code
            );
            assert!(
                !html.contains("__G10S_"),
                "unreplaced __G10S_ placeholder in rendered HTML for {}",
                code
            );
            let expected_init_lang = format!("const INITIAL_LANG = \"{}\";", code);
            assert!(
                html.contains(&expected_init_lang),
                "missing INITIAL_LANG injection for {}",
                code
            );
        }

        srv.stop();
    }

    #[test]
    fn http_api_all_10_languages_config_roundtrip_preserves_mappings() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "rt10_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        for meta in crate::i18n::SUPPORTED_LANGUAGES {
            let ver_before = state.state_version.load(Ordering::Acquire);
            let payload = format!(
                r#"{{
                    "version": 1,
                    "language": "{}",
                    "active_profile": "기본",
                    "target_devices": [{{"vid_pid": "1915:1025", "label": "G10S"}}],
                    "profiles": [{{
                        "name": "기본",
                        "mappings": {{
                            "consumer_mic": {{ "type": "shortcut", "modifiers": ["ctrl"], "key": "K" }}
                        }}
                    }}]
                }}"#,
                meta.code
            );
            let (code, body) = loopback_http_call(
                port,
                "POST",
                "/api/config",
                Some("rt10_tok"),
                Some(&payload),
            )
            .unwrap();
            assert_eq!(code, 200, "POST /api/config failed for {}", meta.code);
            let res_json = parse_json(&body).unwrap();
            assert_eq!(
                res_json
                    .get("config")
                    .and_then(|c| c.get("language"))
                    .and_then(|v| v.as_str()),
                Some(meta.code)
            );
            assert!(state.state_version.load(Ordering::Acquire) > ver_before);
            assert_eq!(state.config.read().unwrap().active_mappings_map().len(), 1);
        }

        srv.stop();
    }

    #[test]
    fn http_api_advanced_mode_status_events_and_config_toggle() {
        let (tx, _rx) = mpsc::channel();
        let state = Arc::new(AppState::new(
            Config::default(),
            None,
            "adv_tok".to_string(),
            tx,
        ));
        let srv = start_http_server(Arc::clone(&state)).unwrap();
        let port = srv.port;

        // 1. 초기 상태는 advanced_mode = false
        let (st0_code, st0_body) =
            loopback_http_call(port, "GET", "/api/status", Some("adv_tok"), None).unwrap();
        assert_eq!(st0_code, 200);
        assert_eq!(
            parse_json(&st0_body)
                .unwrap()
                .get("advanced_mode")
                .and_then(|v| v.as_bool()),
            Some(false)
        );
        let (ev0_code, ev0_body) = loopback_http_call(
            port,
            "GET",
            "/api/events?since=0&det_since=0&wait=0",
            Some("adv_tok"),
            None,
        )
        .unwrap();
        assert_eq!(ev0_code, 200);
        assert_eq!(
            parse_json(&ev0_body)
                .unwrap()
                .get("advanced_mode")
                .and_then(|v| v.as_bool()),
            Some(false)
        );

        // 2. advanced_mode = true 전환 + 매핑/타이밍/장치 무손실 + SSR body class 주입 검증
        let payload_true = r#"{
            "version": 1,
            "language": "ko",
            "advanced_mode": true,
            "active_profile": "기본",
            "double_press_ms": 300,
            "long_press_ms": 500,
            "target_devices": [{"vid_pid": "1915:1025", "label": "G10S"}],
            "profiles": [{
                "name": "기본",
                "mappings": {
                    "consumer_mic": { "type": "shortcut", "modifiers": ["ctrl"], "key": "M" }
                }
            }]
        }"#;
        let (on_code, on_body) = loopback_http_call(
            port,
            "POST",
            "/api/config",
            Some("adv_tok"),
            Some(payload_true),
        )
        .unwrap();
        assert_eq!(on_code, 200);
        let on_json = parse_json(&on_body).unwrap();
        assert_eq!(
            on_json
                .get("config")
                .and_then(|c| c.get("advanced_mode"))
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(state.config.read().unwrap().active_mappings_map().len(), 1);
        assert_eq!(state.timing_config().double_press_ms, 300);

        let (_, st1_body) =
            loopback_http_call(port, "GET", "/api/status", Some("adv_tok"), None).unwrap();
        assert_eq!(
            parse_json(&st1_body)
                .unwrap()
                .get("advanced_mode")
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        let (_, ev1_body) = loopback_http_call(
            port,
            "GET",
            "/api/events?since=0&det_since=0&wait=0",
            Some("adv_tok"),
            None,
        )
        .unwrap();
        assert_eq!(
            parse_json(&ev1_body)
                .unwrap()
                .get("advanced_mode")
                .and_then(|v| v.as_bool()),
            Some(true)
        );

        let html_req = HttpRequest {
            method: "GET".to_string(),
            path: "/".to_string(),
            query: "t=adv_tok".to_string(),
            headers: vec![("host".to_string(), format!("127.0.0.1:{}", port))],
            body: Vec::new(),
        };
        let html_resp = route_request(&html_req, &state);
        assert_eq!(html_resp.status_code, 200);
        let html_str = String::from_utf8(html_resp.body).unwrap();
        assert!(html_str.contains("<body class=\"advanced-mode\">"));
        assert!(html_str.contains("const INITIAL_ADVANCED = true;"));
        assert!(!html_str.contains("__G10S_"));

        // 3. 비bool advanced_mode -> 400 거부 & 기존 true + 매핑 보존
        for bad in [
            r#"{"version":1,"language":"ko","advanced_mode":"yes","active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
            r#"{"version":1,"language":"ko","advanced_mode":1,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
        ] {
            let (bad_code, _) =
                loopback_http_call(port, "POST", "/api/config", Some("adv_tok"), Some(bad))
                    .unwrap();
            assert_eq!(bad_code, 400, "expected 400 for {}", bad);
        }
        assert!(state.config.read().unwrap().advanced_mode);
        assert_eq!(state.config.read().unwrap().active_mappings_map().len(), 1);

        // 4. advanced_mode 생략 payload -> false 정규화
        let omitted = r#"{
            "version": 1,
            "language": "ko",
            "active_profile": "기본",
            "profiles": [{
                "name": "기본",
                "mappings": {
                    "consumer_mic": { "type": "shortcut", "modifiers": ["ctrl"], "key": "M" }
                }
            }]
        }"#;
        let (om_code, om_body) = loopback_http_call(
            port,
            "POST",
            "/api/config",
            Some("adv_tok"),
            Some(omitted),
        )
        .unwrap();
        assert_eq!(om_code, 200);
        assert_eq!(
            parse_json(&om_body)
                .unwrap()
                .get("config")
                .and_then(|c| c.get("advanced_mode"))
                .and_then(|v| v.as_bool()),
            Some(false)
        );
        assert_eq!(state.config.read().unwrap().active_mappings_map().len(), 1);

        srv.stop();
    }
}
