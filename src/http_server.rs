//! 내장 HTTP/1.1 로컬 서버 (`127.0.0.1:0` + 세션 토큰 인증).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::buttons::{ALL_BUTTONS, UNSUPPORTED_BUTTONS};
use crate::config::Config;
use crate::json::{parse_json, to_json_compact, JsonValue};
use crate::state::AppState;
use crate::win32;

const UI_HTML: &str = include_str!("ui.html");
const MAX_BODY_BYTES: usize = 1024 * 1024;
const MAX_HEADER_BYTES: usize = 32 * 1024;

pub struct HttpServerHandle {
    pub port: u16,
    stop_flag: Arc<std::sync::atomic::AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl HttpServerHandle {
    pub fn stop(mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

pub fn start_http_server(state: Arc<AppState>) -> Result<HttpServerHandle, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("내장 HTTP 서버 바인딩 실패: {}", e))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("포트 확인 실패: {}", e))?
        .port();
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("HTTP 리스너 논블로킹 설정 실패: {}", e))?;
    state.port.store(port as u32, Ordering::Release);

    let stop_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop_flag);
    let state_clone = Arc::clone(&state);

    let join = thread::Builder::new()
        .name("g10s-http-server".to_string())
        .spawn(move || {
            while !stop_clone.load(Ordering::Acquire) && !state_clone.shutdown.load(Ordering::Acquire)
            {
                match listener.accept() {
                    Ok((stream, _addr)) => {
                        let st = Arc::clone(&state_clone);
                        thread::spawn(move || handle_client(stream, &st));
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => {
                        thread::sleep(Duration::from_millis(50));
                    }
                }
            }
        })
        .map_err(|e| format!("HTTP 서버 스레드 시작 실패: {}", e))?;

    Ok(HttpServerHandle {
        port,
        stop_flag,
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
                return Err(HttpResponse::json_err(400, "빈 요청입니다"));
            }
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
                if buf.len() > MAX_HEADER_BYTES {
                    return Err(HttpResponse::json_err(413, "HTTP 헤더가 너무 큽니다"));
                }
            }
            Err(_) => {
                return Err(HttpResponse::json_err(400, "요청 읽기 실패 또는 시간 초과"));
            }
        }
    }

    let header_str = std::str::from_utf8(&buf[..header_end - 4])
        .map_err(|_| HttpResponse::json_err(400, "유효하지 않은 헤더 인코딩"))?;
    let mut lines = header_str.split("\r\n");
    let req_line = lines
        .next()
        .ok_or_else(|| HttpResponse::json_err(400, "요청 라인 누락"))?;
    let mut parts = req_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| HttpResponse::json_err(400, "HTTP 메서드 누락"))?
        .to_ascii_uppercase();
    let target = parts
        .next()
        .ok_or_else(|| HttpResponse::json_err(400, "요청 경로 누락"))?;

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
                    HttpResponse::json_err(400, "잘못된 Content-Length 헤더")
                })?;
                if content_len > MAX_BODY_BYTES {
                    return Err(HttpResponse::json_err(413, "요청 본문이 너무 큽니다"));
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
                return Err(HttpResponse::json_err(400, "요청 본문이 불완전합니다"));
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
            return HttpResponse::json_err(403, "허용되지 않은 Host 헤더입니다");
        }
    }

    let provided_token = header_value(req, "x-auth-token")
        .or_else(|| query_param(&req.query, "t"))
        .unwrap_or("");
    if !constant_time_eq(provided_token.as_bytes(), state.auth_token.as_bytes()) {
        return HttpResponse::json_err(401, "유효한 세션 토큰이 필요합니다");
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") => {
            let rendered = UI_HTML.replace("__G10S_TOKEN__", &state.auth_token);
            HttpResponse::html(rendered)
        }
        ("GET", "/api/status") => handle_get_status(state),
        ("GET", "/api/config") => {
            let cfg = state.config.read().unwrap().clone();
            HttpResponse::json(200, &cfg.to_json())
        }
        ("POST", "/api/config") => handle_post_config(&req.body, state),
        ("POST", "/api/config/import") => handle_post_import(&req.body, state),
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
        ("POST", "/api/pause") => handle_pause(&req.body, state),
        ("POST", "/api/recording") => handle_recording(&req.body, state),
        ("POST", "/api/learn") => handle_learn(&req.body, state),
        ("POST", "/api/autostart") => handle_autostart(&req.body, state),
        ("GET", "/api/devices") => handle_get_devices(state),
        ("GET", "/api/events") => {
            let since = query_param(&req.query, "since")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let (events, det_seq, det_btn) = state.events_since(since);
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
                ]),
            )
        }
        ("POST", "/api/events/clear") => {
            state.clear_events();
            HttpResponse::json(200, &JsonValue::object(vec![("ok", JsonValue::Bool(true))]))
        }
        _ => HttpResponse::json_err(404, "존재하지 않는 API 경로입니다"),
    }
}

fn handle_get_status(state: &AppState) -> HttpResponse {
    let cfg = state.config.read().unwrap().clone();
    let devices = state.devices.read().unwrap().clone();
    let target_count = devices.iter().filter(|d| d.is_target).count();
    let autostart = win32::get_autostart_enabled();

    let buttons_json: Vec<JsonValue> = ALL_BUTTONS
        .iter()
        .map(|b| {
            JsonValue::object(vec![
                ("key", JsonValue::String(b.key.to_string())),
                ("label", JsonValue::String(b.label.to_string())),
                ("channel", JsonValue::String(b.channel.label_ko().to_string())),
                ("code_hint", JsonValue::String(b.code_hint.to_string())),
                (
                    "interface_hint",
                    JsonValue::String(b.interface_hint.to_string()),
                ),
                ("description", JsonValue::String(b.description.to_string())),
            ])
        })
        .collect();

    let unsupported_json: Vec<JsonValue> = UNSUPPORTED_BUTTONS
        .iter()
        .map(|u| {
            JsonValue::object(vec![
                ("key", JsonValue::String(u.key.to_string())),
                ("label", JsonValue::String(u.label.to_string())),
                ("reason", JsonValue::String(u.reason.to_string())),
            ])
        })
        .collect();

    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("paused", JsonValue::Bool(state.is_paused())),
            ("recording_shortcut", JsonValue::Bool(state.is_recording())),
            ("learn_mode", JsonValue::Bool(state.is_learn_mode())),
            ("autostart", JsonValue::Bool(autostart)),
            (
                "active_profile",
                JsonValue::String(cfg.active_profile.clone()),
            ),
            (
                "port",
                JsonValue::Number(state.port.load(Ordering::Acquire) as f64),
            ),
            ("target_device_count", JsonValue::Number(target_count as f64)),
            (
                "total_device_count",
                JsonValue::Number(devices.len() as f64),
            ),
            (
                "config_path",
                JsonValue::String(
                    state
                        .config_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "(메모리 모드)".to_string()),
                ),
            ),
            ("config", cfg.to_json()),
            ("buttons", JsonValue::Array(buttons_json)),
            ("unsupported_buttons", JsonValue::Array(unsupported_json)),
        ]),
    )
}

fn parse_body_str(body: &[u8]) -> Result<&str, HttpResponse> {
    std::str::from_utf8(body).map_err(|_| HttpResponse::json_err(400, "UTF-8 본문이 아닙니다"))
}

fn handle_post_config(body: &[u8], state: &AppState) -> HttpResponse {
    let text = match parse_body_str(body) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let cfg = match Config::from_json_str(text) {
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
        return HttpResponse::json_err(400, "'name' 필드가 필요합니다");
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
        return HttpResponse::json_err(400, "'paused' 불리언 필드가 필요합니다");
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
        return HttpResponse::json_err(400, "'recording' 불리언 필드가 필요합니다");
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
        return HttpResponse::json_err(400, "'learn' 불리언 필드가 필요합니다");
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
        return HttpResponse::json_err(400, "'enabled' 불리언 필드가 필요합니다");
    };
    if let Err(e) = win32::set_autostart_enabled(enabled) {
        return HttpResponse::json_err(500, &e);
    }
    state.notify_tray_refresh();
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("ok", JsonValue::Bool(true)),
            ("autostart", JsonValue::Bool(win32::get_autostart_enabled())),
        ]),
    )
}

fn handle_get_devices(state: &AppState) -> HttpResponse {
    state.refresh_devices();
    let devices = state.devices.read().unwrap().clone();
    let arr: Vec<JsonValue> = devices
        .iter()
        .map(|d| {
            JsonValue::object(vec![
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
            ])
        })
        .collect();
    let target_count = devices.iter().filter(|d| d.is_target).count();
    HttpResponse::json(
        200,
        &JsonValue::object(vec![
            ("target_count", JsonValue::Number(target_count as f64)),
            ("total_count", JsonValue::Number(devices.len() as f64)),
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
        .map_err(|e| format!("루프백 HTTP 연결 실패: {}", e))?;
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
        .map_err(|e| format!("HTTP 요청 전송 실패: {}", e))?;
    if !body_bytes.is_empty() {
        stream
            .write_all(body_bytes)
            .map_err(|e| format!("HTTP 본문 전송 실패: {}", e))?;
    }
    stream.flush().ok();

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("HTTP 응답 수신 실패: {}", e))?;
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, resp_body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "잘못된 HTTP 응답 형식".to_string())?;
    let status_line = head.lines().next().unwrap_or("");
    let code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| format!("상태 코드 파싱 실패: '{}'", status_line))?;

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
            Some("기본")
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
            "active_profile": "기본",
            "target_devices": [{"vid_pid": "1915:1025", "label": "G10S"}],
            "profiles": [{
                "name": "기본",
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

        srv.stop();
    }
}
