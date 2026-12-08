//! 리매핑 액션 모델, 단축키 파서/검증, SendInput 및 비동기 Action Worker 스레드.

use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::thread;

use crate::buttons::ButtonId;
use crate::correlator::HookMouseButton;
use crate::json::JsonValue;
use crate::state::{AppState, MonitorEventEntry};
use crate::trigger_engine::{NativeReplay, TriggerKind};
use crate::win32::{
    self, Input, InputUnion, KeybdInput, MouseInput, INPUT_KEYBOARD, INPUT_MOUSE,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1, XBUTTON2,
};

/// 자체 주입한 입력을 훅에서 즉시 통과시키기 위한 표식.
pub const MAGIC_EXTRA: usize = 0x4731_3053;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Modifier {
    Ctrl,
    Shift,
    Alt,
    Win,
}

impl Modifier {
    pub fn as_str(self) -> &'static str {
        match self {
            Modifier::Ctrl => "ctrl",
            Modifier::Shift => "shift",
            Modifier::Alt => "alt",
            Modifier::Win => "win",
        }
    }

    pub fn display_str(self) -> &'static str {
        match self {
            Modifier::Ctrl => "Ctrl",
            Modifier::Shift => "Shift",
            Modifier::Alt => "Alt",
            Modifier::Win => "Win",
        }
    }

    pub fn vk(self) -> u16 {
        match self {
            Modifier::Ctrl => 0x11,  // VK_CONTROL
            Modifier::Shift => 0x10, // VK_SHIFT
            Modifier::Alt => 0x12,   // VK_MENU
            Modifier::Win => 0x5B,   // VK_LWIN
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "lctrl" | "rctrl" => Some(Modifier::Ctrl),
            "shift" | "lshift" | "rshift" => Some(Modifier::Shift),
            "alt" | "menu" | "lalt" | "ralt" => Some(Modifier::Alt),
            "win" | "lwin" | "rwin" | "meta" | "super" => Some(Modifier::Win),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseAction {
    LeftClick,
    RightClick,
    MiddleClick,
    XButton1,
    XButton2,
    WheelUp,
    WheelDown,
}

impl MouseAction {
    pub fn as_str(self) -> &'static str {
        match self {
            MouseAction::LeftClick => "left_click",
            MouseAction::RightClick => "right_click",
            MouseAction::MiddleClick => "middle_click",
            MouseAction::XButton1 => "xbutton1",
            MouseAction::XButton2 => "xbutton2",
            MouseAction::WheelUp => "wheel_up",
            MouseAction::WheelDown => "wheel_down",
        }
    }

    #[allow(dead_code)]
    pub fn label_ko(self) -> &'static str {
        match self {
            MouseAction::LeftClick => "마우스 좌클릭",
            MouseAction::RightClick => "마우스 우클릭",
            MouseAction::MiddleClick => "마우스 중클릭",
            MouseAction::XButton1 => "마우스 뒤로 (X1)",
            MouseAction::XButton2 => "마우스 앞으로 (X2)",
            MouseAction::WheelUp => "마우스 휠 위",
            MouseAction::WheelDown => "마우스 휠 아래",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            MouseAction::LeftClick => "Left Click",
            MouseAction::RightClick => "Right Click",
            MouseAction::MiddleClick => "Middle Click",
            MouseAction::XButton1 => "Back (XButton1)",
            MouseAction::XButton2 => "Forward (XButton2)",
            MouseAction::WheelUp => "Scroll Wheel Up",
            MouseAction::WheelDown => "Scroll Wheel Down",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "left_click" | "left" => Some(MouseAction::LeftClick),
            "right_click" | "right" => Some(MouseAction::RightClick),
            "middle_click" | "middle" => Some(MouseAction::MiddleClick),
            "xbutton1" | "back" => Some(MouseAction::XButton1),
            "xbutton2" | "forward" => Some(MouseAction::XButton2),
            "wheel_up" | "wheelup" => Some(MouseAction::WheelUp),
            "wheel_down" | "wheeldown" => Some(MouseAction::WheelDown),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    PlayPause,
    PrevTrack,
    NextTrack,
    Stop,
    VolumeUp,
    VolumeDown,
    Mute,
}

impl MediaAction {
    pub fn as_str(self) -> &'static str {
        match self {
            MediaAction::PlayPause => "play_pause",
            MediaAction::PrevTrack => "prev_track",
            MediaAction::NextTrack => "next_track",
            MediaAction::Stop => "stop",
            MediaAction::VolumeUp => "volume_up",
            MediaAction::VolumeDown => "volume_down",
            MediaAction::Mute => "mute",
        }
    }

    #[allow(dead_code)]
    pub fn label_ko(self) -> &'static str {
        match self {
            MediaAction::PlayPause => "미디어 재생/일시정지",
            MediaAction::PrevTrack => "이전 트랙",
            MediaAction::NextTrack => "다음 트랙",
            MediaAction::Stop => "미디어 정지",
            MediaAction::VolumeUp => "볼륨 +",
            MediaAction::VolumeDown => "볼륨 -",
            MediaAction::Mute => "음소거",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            MediaAction::PlayPause => "Play / Pause",
            MediaAction::PrevTrack => "Previous Track",
            MediaAction::NextTrack => "Next Track",
            MediaAction::Stop => "Stop",
            MediaAction::VolumeUp => "Volume +",
            MediaAction::VolumeDown => "Volume -",
            MediaAction::Mute => "Mute",
        }
    }

    pub fn vk(self) -> u16 {
        match self {
            MediaAction::PlayPause => 0xB3,  // VK_MEDIA_PLAY_PAUSE
            MediaAction::PrevTrack => 0xB1,  // VK_MEDIA_PREV_TRACK
            MediaAction::NextTrack => 0xB0,  // VK_MEDIA_NEXT_TRACK
            MediaAction::Stop => 0xB2,       // VK_MEDIA_STOP
            MediaAction::VolumeUp => 0xAF,   // VK_VOLUME_UP
            MediaAction::VolumeDown => 0xAE, // VK_VOLUME_DOWN
            MediaAction::Mute => 0xAD,       // VK_VOLUME_MUTE
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "play_pause" | "playpause" => Some(MediaAction::PlayPause),
            "prev_track" | "prev" => Some(MediaAction::PrevTrack),
            "next_track" | "next" => Some(MediaAction::NextTrack),
            "stop" => Some(MediaAction::Stop),
            "volume_up" | "vol_up" => Some(MediaAction::VolumeUp),
            "volume_down" | "vol_down" => Some(MediaAction::VolumeDown),
            "mute" => Some(MediaAction::Mute),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Passthrough,
    Block,
    Shortcut {
        modifiers: Vec<Modifier>,
        key: String,
    },
    Mouse {
        action: MouseAction,
    },
    Media {
        action: MediaAction,
    },
    Launch {
        program: String,
        args: String,
    },
}

impl Default for Action {
    fn default() -> Self {
        Action::Passthrough
    }
}

impl Action {
    pub fn is_passthrough(&self) -> bool {
        matches!(self, Action::Passthrough)
    }

    #[allow(dead_code)]
    pub fn describe_ko(&self) -> String {
        match self {
            Action::Passthrough => "원본 유지".to_string(),
            Action::Block => "입력 차단 (무시)".to_string(),
            Action::Shortcut { modifiers, key } => {
                format!("단축키: {}", format_shortcut(modifiers, key))
            }
            Action::Mouse { action } => action.label_ko().to_string(),
            Action::Media { action } => action.label_ko().to_string(),
            Action::Launch { program, args } => {
                if args.trim().is_empty() {
                    format!("실행: {}", program)
                } else {
                    format!("실행: {} {}", program, args)
                }
            }
        }
    }

    pub fn describe_en(&self) -> String {
        match self {
            Action::Passthrough => "Passthrough".to_string(),
            Action::Block => "Block Input (Ignore)".to_string(),
            Action::Shortcut { modifiers, key } => {
                format!("Shortcut: {}", format_shortcut(modifiers, key))
            }
            Action::Mouse { action } => action.label_en().to_string(),
            Action::Media { action } => action.label_en().to_string(),
            Action::Launch { program, args } => {
                if args.trim().is_empty() {
                    format!("Launch: {}", program)
                } else {
                    format!("Launch: {} {}", program, args)
                }
            }
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        match self {
            Action::Passthrough | Action::Block | Action::Mouse { .. } | Action::Media { .. } => {
                Ok(())
            }
            Action::Shortcut { modifiers, key } => {
                let mut seen = Vec::new();
                for m in modifiers {
                    if !seen.contains(m) {
                        seen.push(*m);
                    }
                }
                if key_name_to_vk(key).is_none() {
                    return Err(format!("Unknown shortcut key name: '{}'", key));
                }
                Ok(())
            }
            Action::Launch { program, args } => {
                if program.trim().is_empty() {
                    return Err("Program/command path to execute is empty".to_string());
                }
                if program.contains('\0') || args.contains('\0') {
                    return Err("Launch path or arguments cannot contain null bytes".to_string());
                }
                Ok(())
            }
        }
    }

    pub fn to_json(&self) -> JsonValue {
        match self {
            Action::Passthrough => JsonValue::object(vec![("type", JsonValue::String("passthrough".to_string()))]),
            Action::Block => JsonValue::object(vec![("type", JsonValue::String("block".to_string()))]),
            Action::Shortcut { modifiers, key } => JsonValue::object(vec![
                ("type", JsonValue::String("shortcut".to_string())),
                (
                    "modifiers",
                    JsonValue::Array(
                        modifiers
                            .iter()
                            .map(|m| JsonValue::String(m.as_str().to_string()))
                            .collect(),
                    ),
                ),
                ("key", JsonValue::String(canonical_key_name(key))),
            ]),
            Action::Mouse { action } => JsonValue::object(vec![
                ("type", JsonValue::String("mouse".to_string())),
                ("action", JsonValue::String(action.as_str().to_string())),
            ]),
            Action::Media { action } => JsonValue::object(vec![
                ("type", JsonValue::String("media".to_string())),
                ("action", JsonValue::String(action.as_str().to_string())),
            ]),
            Action::Launch { program, args } => JsonValue::object(vec![
                ("type", JsonValue::String("launch".to_string())),
                ("program", JsonValue::String(program.clone())),
                ("args", JsonValue::String(args.clone())),
            ]),
        }
    }

    pub fn from_json(v: &JsonValue) -> Result<Self, String> {
        let ty = v
            .get("type")
            .and_then(|x| x.as_str())
            .ok_or_else(|| "Action object is missing 'type' field".to_string())?;
        let action = match ty.trim().to_ascii_lowercase().as_str() {
            "passthrough" | "none" | "original" => Action::Passthrough,
            "block" | "ignore" => Action::Block,
            "shortcut" => {
                let mut modifiers = Vec::new();
                if let Some(arr) = v.get("modifiers").and_then(|m| m.as_array()) {
                    for item in arr {
                        let ms = item
                            .as_str()
                            .ok_or_else(|| "Each modifier item must be a string".to_string())?;
                        let m = Modifier::parse(ms)
                            .ok_or_else(|| format!("Unsupported modifier key: '{}'", ms))?;
                        if !modifiers.contains(&m) {
                            modifiers.push(m);
                        }
                    }
                    modifiers.sort();
                }
                let raw_key = v
                    .get("key")
                    .and_then(|k| k.as_str())
                    .ok_or_else(|| "Shortcut action requires 'key'".to_string())?;
                let key = canonical_key_name(raw_key);
                Action::Shortcut { modifiers, key }
            }
            "mouse" => {
                let act_s = v
                    .get("action")
                    .and_then(|x| x.as_str())
                    .ok_or_else(|| "Mouse action requires 'action' field".to_string())?;
                let act = MouseAction::parse(act_s)
                    .ok_or_else(|| format!("Unknown mouse action: '{}'", act_s))?;
                Action::Mouse { action: act }
            }
            "media" => {
                let act_s = v
                    .get("action")
                    .and_then(|x| x.as_str())
                    .ok_or_else(|| "Media action requires 'action' field".to_string())?;
                let act = MediaAction::parse(act_s)
                    .ok_or_else(|| format!("Unknown media action: '{}'", act_s))?;
                Action::Media { action: act }
            }
            "launch" => {
                let program = v
                    .get("program")
                    .and_then(|x| x.as_str())
                    .ok_or_else(|| "Launch action requires 'program' field".to_string())?
                    .to_string();
                let args = v
                    .get("args")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                Action::Launch { program, args }
            }
            other => return Err(format!("Unknown action type: '{}'", other)),
        };
        action.validate()?;
        Ok(action)
    }
}

pub fn format_shortcut(modifiers: &[Modifier], key: &str) -> String {
    let mut parts: Vec<String> = modifiers
        .iter()
        .map(|m| m.display_str().to_string())
        .collect();
    parts.push(canonical_key_name(key));
    parts.join(" + ")
}

#[cfg(test)]
pub fn parse_shortcut_str(s: &str) -> Result<(Vec<Modifier>, String), String> {
    let parts: Vec<&str> = s.split('+').map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Err("Shortcut string is empty".to_string());
    }
    let mut modifiers = Vec::new();
    let mut main_key: Option<String> = None;
    for (idx, part) in parts.iter().enumerate() {
        if idx + 1 < parts.len() {
            if let Some(m) = Modifier::parse(part) {
                if !modifiers.contains(&m) {
                    modifiers.push(m);
                }
                continue;
            }
            return Err(format!("Unknown modifier '{}' in shortcut '{}'", part, s));
        } else {
            if Modifier::parse(part).is_some() {
                return Err(format!("Only modifier keys specified without a primary key: '{}'", s));
            }
            let canon = canonical_key_name(part);
            if key_name_to_vk(&canon).is_none() {
                return Err(format!("Unknown key '{}' in shortcut '{}'", part, s));
            }
            main_key = Some(canon);
        }
    }
    modifiers.sort();
    Ok((modifiers, main_key.unwrap()))
}

pub fn canonical_key_name(raw: &str) -> String {
    let t = raw.trim();
    if t.len() == 1 {
        let ch = t.chars().next().unwrap();
        if ch.is_ascii_alphabetic() {
            return ch.to_ascii_uppercase().to_string();
        }
        if ch.is_ascii_digit() {
            return ch.to_string();
        }
    }
    let upper = t.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(n) = rest.parse::<u8>() {
            if (1..=24).contains(&n) {
                return format!("F{}", n);
            }
        }
    }
    match upper.as_str() {
        "RETURN" | "ENTER" => "Enter".to_string(),
        "SPACE" | "SPACEBAR" | " " => "Space".to_string(),
        "TAB" => "Tab".to_string(),
        "ESC" | "ESCAPE" => "Esc".to_string(),
        "BACK" | "BACKSPACE" => "Backspace".to_string(),
        "DEL" | "DELETE" => "Delete".to_string(),
        "INS" | "INSERT" => "Insert".to_string(),
        "HOME" => "Home".to_string(),
        "END" => "End".to_string(),
        "PGUP" | "PAGEUP" | "PRIOR" => "PageUp".to_string(),
        "PGDN" | "PAGEDOWN" | "NEXT" => "PageDown".to_string(),
        "UP" | "ARROWUP" => "Up".to_string(),
        "DOWN" | "ARROWDOWN" => "Down".to_string(),
        "LEFT" | "ARROWLEFT" => "Left".to_string(),
        "RIGHT" | "ARROWRIGHT" => "Right".to_string(),
        "PRTSC" | "PRINTSCREEN" | "SNAPSHOT" => "PrintScreen".to_string(),
        "PAUSE" | "BREAK" => "Pause".to_string(),
        "CAPSLOCK" => "CapsLock".to_string(),
        "NUMLOCK" => "NumLock".to_string(),
        "SCROLLLOCK" | "SCROLL" => "ScrollLock".to_string(),
        "APPS" | "CONTEXTMENU" | "MENU" => "Apps".to_string(),
        "NUMPAD0" => "Numpad0".to_string(),
        "NUMPAD1" => "Numpad1".to_string(),
        "NUMPAD2" => "Numpad2".to_string(),
        "NUMPAD3" => "Numpad3".to_string(),
        "NUMPAD4" => "Numpad4".to_string(),
        "NUMPAD5" => "Numpad5".to_string(),
        "NUMPAD6" => "Numpad6".to_string(),
        "NUMPAD7" => "Numpad7".to_string(),
        "NUMPAD8" => "Numpad8".to_string(),
        "NUMPAD9" => "Numpad9".to_string(),
        "NUMPADADD" | "ADD" => "NumpadAdd".to_string(),
        "NUMPADSUBTRACT" | "SUBTRACT" => "NumpadSubtract".to_string(),
        "NUMPADMULTIPLY" | "MULTIPLY" => "NumpadMultiply".to_string(),
        "NUMPADDIVIDE" | "DIVIDE" => "NumpadDivide".to_string(),
        "NUMPADDECIMAL" | "DECIMAL" => "NumpadDecimal".to_string(),
        "BROWSERBACK" => "BrowserBack".to_string(),
        "BROWSERFORWARD" => "BrowserForward".to_string(),
        "BROWSERREFRESH" => "BrowserRefresh".to_string(),
        "BROWSERHOME" => "BrowserHome".to_string(),
        "HANGUL" | "KANA" | "HANGEUL" => "Hangul".to_string(),
        "HANJA" | "KANJI" => "Hanja".to_string(),
        _ => t.to_string(),
    }
}

pub fn key_name_to_vk(name: &str) -> Option<u16> {
    let t = name.trim();
    if t.len() == 1 {
        let b = t.as_bytes()[0];
        if b.is_ascii_alphabetic() {
            return Some(b.to_ascii_uppercase() as u16);
        }
        if b.is_ascii_digit() {
            return Some(b as u16);
        }
        return match b {
            b';' => Some(0xBA),
            b'=' => Some(0xBB),
            b',' => Some(0xBC),
            b'-' => Some(0xBD),
            b'.' => Some(0xBE),
            b'/' => Some(0xBF),
            b'`' => Some(0xC0),
            b'[' => Some(0xDB),
            b'\\' => Some(0xDC),
            b']' => Some(0xDD),
            b'\'' => Some(0xDE),
            _ => None,
        };
    }

    let upper = t.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(n) = rest.parse::<u16>() {
            if (1..=24).contains(&n) {
                return Some(0x70 + (n - 1)); // VK_F1..VK_F24
            }
        }
    }

    if let Some(hex) = upper.strip_prefix("VK_0X").or_else(|| upper.strip_prefix("VK_")) {
        if let Ok(v) = u16::from_str_radix(hex, 16) {
            if (1..=0xFE).contains(&v) {
                return Some(v);
            }
        }
    }

    match upper.as_str() {
        "RETURN" | "ENTER" => Some(0x0D),
        "SPACE" | "SPACEBAR" => Some(0x20),
        "TAB" => Some(0x09),
        "ESC" | "ESCAPE" => Some(0x1B),
        "BACK" | "BACKSPACE" => Some(0x08),
        "DEL" | "DELETE" => Some(0x2E),
        "INS" | "INSERT" => Some(0x2D),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PGUP" | "PAGEUP" | "PRIOR" => Some(0x21),
        "PGDN" | "PAGEDOWN" | "NEXT" => Some(0x22),
        "UP" | "ARROWUP" => Some(0x26),
        "DOWN" | "ARROWDOWN" => Some(0x28),
        "LEFT" | "ARROWLEFT" => Some(0x25),
        "RIGHT" | "ARROWRIGHT" => Some(0x27),
        "PRTSC" | "PRINTSCREEN" | "SNAPSHOT" => Some(0x2C),
        "PAUSE" | "BREAK" => Some(0x13),
        "CAPSLOCK" => Some(0x14),
        "NUMLOCK" => Some(0x90),
        "SCROLLLOCK" | "SCROLL" => Some(0x91),
        "APPS" | "CONTEXTMENU" | "MENU" => Some(0x5D),
        "NUMPAD0" => Some(0x60),
        "NUMPAD1" => Some(0x61),
        "NUMPAD2" => Some(0x62),
        "NUMPAD3" => Some(0x63),
        "NUMPAD4" => Some(0x64),
        "NUMPAD5" => Some(0x65),
        "NUMPAD6" => Some(0x66),
        "NUMPAD7" => Some(0x67),
        "NUMPAD8" => Some(0x68),
        "NUMPAD9" => Some(0x69),
        "NUMPADMULTIPLY" | "MULTIPLY" => Some(0x6A),
        "NUMPADADD" | "ADD" => Some(0x6B),
        "NUMPADSUBTRACT" | "SUBTRACT" => Some(0x6D),
        "NUMPADDECIMAL" | "DECIMAL" => Some(0x6E),
        "NUMPADDIVIDE" | "DIVIDE" => Some(0x6F),
        "BROWSERBACK" => Some(0xA6),
        "BROWSERFORWARD" => Some(0xA7),
        "BROWSERREFRESH" => Some(0xA8),
        "BROWSERHOME" => Some(0xAC),
        "HANGUL" | "KANA" | "HANGEUL" => Some(0x15),
        "HANJA" | "KANJI" => Some(0x19),
        "SEMICOLON" => Some(0xBA),
        "EQUAL" => Some(0xBB),
        "COMMA" => Some(0xBC),
        "MINUS" => Some(0xBD),
        "PERIOD" => Some(0xBE),
        "SLASH" => Some(0xBF),
        "BACKQUOTE" => Some(0xC0),
        "BRACKETLEFT" => Some(0xDB),
        "BACKSLASH" => Some(0xDC),
        "BRACKETRIGHT" => Some(0xDD),
        "QUOTE" => Some(0xDE),
        _ => None,
    }
}

fn is_extended_vk(vk: u16) -> bool {
    matches!(
        vk,
        0x21..=0x28 // PageUp, PageDown, End, Home, Left, Up, Right, Down
            | 0x2C    // PrintScreen
            | 0x2D    // Insert
            | 0x2E    // Delete
            | 0x5B    // LWin
            | 0x5C    // RWin
            | 0x5D    // Apps
            | 0x6F    // NumpadDivide
            | 0x90    // NumLock
            | 0xA3    // RCtrl
            | 0xA5    // RAlt
            | 0xA6..=0xB3 // Browser / Media / Volume keys
    )
}

fn send_keyboard_input_sequence(inputs: &[Input]) {
    if inputs.is_empty() {
        return;
    }
    unsafe {
        win32::SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<Input>() as i32,
        );
    }
}

fn make_key_input(vk: u16, key_up: bool) -> Input {
    let mut flags = if key_up { KEYEVENTF_KEYUP } else { 0 };
    if is_extended_vk(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    Input {
        type_: INPUT_KEYBOARD,
        union: InputUnion {
            ki: KeybdInput {
                w_vk: vk,
                w_scan: win32::map_vk_to_scan(vk),
                dw_flags: flags,
                time: 0,
                dw_extra_info: MAGIC_EXTRA,
            },
        },
    }
}

/// 단일 가상 키(DOWN/UP)를 `MAGIC_EXTRA` 및 `KEYEVENTF_EXTENDEDKEY`를 포함해 즉시 전송한다.
pub fn send_single_key_event(vk: u16, key_up: bool) {
    let inputs = [make_key_input(vk, key_up)];
    send_keyboard_input_sequence(&inputs);
}

fn make_mouse_input(dw_flags: u32, mouse_data: u32) -> Input {
    Input {
        type_: INPUT_MOUSE,
        union: InputUnion {
            mi: MouseInput {
                dx: 0,
                dy: 0,
                mouse_data,
                dw_flags,
                time: 0,
                dw_extra_info: MAGIC_EXTRA,
            },
        },
    }
}

pub fn execute_action(action: &Action) -> Result<(), String> {
    match action {
        Action::Passthrough | Action::Block => Ok(()),
        Action::Shortcut { modifiers, key } => {
            let vk = key_name_to_vk(key)
                .ok_or_else(|| format!("Failed to map shortcut key to VK: '{}'", key))?;
            let mut inputs = Vec::with_capacity(modifiers.len() * 2 + 2);
            for m in modifiers {
                inputs.push(make_key_input(m.vk(), false));
            }
            inputs.push(make_key_input(vk, false));
            inputs.push(make_key_input(vk, true));
            for m in modifiers.iter().rev() {
                inputs.push(make_key_input(m.vk(), true));
            }
            send_keyboard_input_sequence(&inputs);
            Ok(())
        }
        Action::Media { action } => {
            let vk = action.vk();
            let inputs = [make_key_input(vk, false), make_key_input(vk, true)];
            send_keyboard_input_sequence(&inputs);
            Ok(())
        }
        Action::Mouse { action } => {
            let inputs: Vec<Input> = match action {
                MouseAction::LeftClick => vec![
                    make_mouse_input(MOUSEEVENTF_LEFTDOWN, 0),
                    make_mouse_input(MOUSEEVENTF_LEFTUP, 0),
                ],
                MouseAction::RightClick => vec![
                    make_mouse_input(MOUSEEVENTF_RIGHTDOWN, 0),
                    make_mouse_input(MOUSEEVENTF_RIGHTUP, 0),
                ],
                MouseAction::MiddleClick => vec![
                    make_mouse_input(MOUSEEVENTF_MIDDLEDOWN, 0),
                    make_mouse_input(MOUSEEVENTF_MIDDLEUP, 0),
                ],
                MouseAction::XButton1 => vec![
                    make_mouse_input(MOUSEEVENTF_XDOWN, XBUTTON1),
                    make_mouse_input(MOUSEEVENTF_XUP, XBUTTON1),
                ],
                MouseAction::XButton2 => vec![
                    make_mouse_input(MOUSEEVENTF_XDOWN, XBUTTON2),
                    make_mouse_input(MOUSEEVENTF_XUP, XBUTTON2),
                ],
                MouseAction::WheelUp => vec![make_mouse_input(MOUSEEVENTF_WHEEL, 120u32)],
                MouseAction::WheelDown => {
                    vec![make_mouse_input(MOUSEEVENTF_WHEEL, (-120i32) as u32)]
                }
            };
            send_keyboard_input_sequence(&inputs);
            Ok(())
        }
        Action::Launch { program, args } => win32::shell_open(program, args),
    }
}

/// `single == Passthrough`인 다중 트리거 버튼이 단타로 확정되었을 때
/// `MAGIC_EXTRA`를 붙여 원본 하드웨어 입력을 무해하게 재주입한다.
pub fn replay_native_input(replay: NativeReplay) -> Result<(), String> {
    match replay {
        NativeReplay::ConsumerRaw => Ok(()),
        NativeReplay::Key(vk) => {
            let inputs = [make_key_input(vk, false), make_key_input(vk, true)];
            send_keyboard_input_sequence(&inputs);
            Ok(())
        }
        NativeReplay::Mouse(btn) => {
            let inputs = match btn {
                HookMouseButton::Left => [
                    make_mouse_input(MOUSEEVENTF_LEFTDOWN, 0),
                    make_mouse_input(MOUSEEVENTF_LEFTUP, 0),
                ],
                HookMouseButton::Right => [
                    make_mouse_input(MOUSEEVENTF_RIGHTDOWN, 0),
                    make_mouse_input(MOUSEEVENTF_RIGHTUP, 0),
                ],
            };
            send_keyboard_input_sequence(&inputs);
            Ok(())
        }
    }
}

#[derive(Debug, Clone)]
pub enum RawCodeLabel {
    Vk(u16),
    Static(&'static str),
    Owned(String),
}

impl RawCodeLabel {
    pub fn into_string(self) -> String {
        match self {
            RawCodeLabel::Vk(vk) => format!("VK 0x{:02X}", vk),
            RawCodeLabel::Static(s) => s.to_string(),
            RawCodeLabel::Owned(s) => s,
        }
    }
}

#[derive(Debug, Clone)]
pub enum WorkerMsg {
    ExecuteAndLog {
        button: ButtonId,
        trigger: TriggerKind,
        channel: &'static str,
        raw_code: RawCodeLabel,
        action: Action,
    },
    ReplayNativeAndLog {
        button: ButtonId,
        trigger: TriggerKind,
        channel: &'static str,
        raw_code: RawCodeLabel,
        replay: NativeReplay,
    },
    TestAction {
        action: Action,
        trigger: Option<TriggerKind>,
    },
    LogOnly {
        button: Option<ButtonId>,
        channel: &'static str,
        raw_code: RawCodeLabel,
        is_target: bool,
        applied_action: &'static str,
    },
    LogOnlyOwned {
        button: Option<ButtonId>,
        channel: &'static str,
        raw_code: String,
        is_target: bool,
        applied_action: &'static str,
    },
    Shutdown,
}

pub fn spawn_action_worker(
    state: Arc<AppState>,
    rx: Receiver<WorkerMsg>,
) -> thread::JoinHandle<()> {
    thread::Builder::new()
        .name("g10s-action-worker".to_string())
        .spawn(move || {
            while let Ok(msg) = rx.recv() {
                match msg {
                    WorkerMsg::ExecuteAndLog {
                        button,
                        trigger,
                        channel,
                        raw_code,
                        action,
                    } => {
                        let res = execute_action(&action);
                        let tag = trigger.monitor_tag_en();
                        let applied = match res {
                            Ok(()) => format!("{} {}", tag, action.describe_en()),
                            Err(e) => format!("{} Launch Error: {}", tag, e),
                        };
                        state.record_event(MonitorEventEntry {
                            seq: 0,
                            timestamp: crate::state::current_hms_ms(),
                            channel: channel.to_string(),
                            raw_code: raw_code.into_string(),
                            button_key: Some(button.key().to_string()),
                            button_label: Some(button.meta().label_en.to_string()),
                            is_target: true,
                            trigger: Some(trigger.as_str().to_string()),
                            applied_action: applied,
                        });
                    }
                    WorkerMsg::ReplayNativeAndLog {
                        button,
                        trigger,
                        channel,
                        raw_code,
                        replay,
                    } => {
                        let res = replay_native_input(replay);
                        let tag = trigger.monitor_tag_en();
                        let applied = match (replay, res) {
                            (NativeReplay::ConsumerRaw, Ok(())) => format!("{} Passthrough", tag),
                            (_, Ok(())) => format!("{} Passthrough (Replayed)", tag),
                            (_, Err(e)) => format!("{} Replay Error: {}", tag, e),
                        };
                        state.record_event(MonitorEventEntry {
                            seq: 0,
                            timestamp: crate::state::current_hms_ms(),
                            channel: channel.to_string(),
                            raw_code: raw_code.into_string(),
                            button_key: Some(button.key().to_string()),
                            button_label: Some(button.meta().label_en.to_string()),
                            is_target: true,
                            trigger: Some(trigger.as_str().to_string()),
                            applied_action: applied,
                        });
                    }
                    WorkerMsg::TestAction { action, trigger } => {
                        let res = execute_action(&action);
                        let trig_prefix = trigger
                            .map(|t| format!("{} ", t.monitor_tag_en()))
                            .unwrap_or_default();
                        let applied = match res {
                            Ok(()) => format!("[Test] {}{}", trig_prefix, action.describe_en()),
                            Err(e) => format!("[Test Error] {}{}", trig_prefix, e),
                        };
                        state.record_event(MonitorEventEntry {
                            seq: 0,
                            timestamp: crate::state::current_hms_ms(),
                            channel: "GUI Test".to_string(),
                            raw_code: "-".to_string(),
                            button_key: None,
                            button_label: None,
                            is_target: true,
                            trigger: trigger.map(|t| t.as_str().to_string()),
                            applied_action: applied,
                        });
                    }
                    WorkerMsg::LogOnly {
                        button,
                        channel,
                        raw_code,
                        is_target,
                        applied_action,
                    } => {
                        state.record_event(MonitorEventEntry {
                            seq: 0,
                            timestamp: crate::state::current_hms_ms(),
                            channel: channel.to_string(),
                            raw_code: raw_code.into_string(),
                            button_key: button.map(|b| b.key().to_string()),
                            button_label: button.map(|b| b.meta().label_en.to_string()),
                            is_target,
                            trigger: None,
                            applied_action: applied_action.to_string(),
                        });
                    }
                    WorkerMsg::LogOnlyOwned {
                        button,
                        channel,
                        raw_code,
                        is_target,
                        applied_action,
                    } => {
                        state.record_event(MonitorEventEntry {
                            seq: 0,
                            timestamp: crate::state::current_hms_ms(),
                            channel: channel.to_string(),
                            raw_code,
                            button_key: button.map(|b| b.key().to_string()),
                            button_label: button.map(|b| b.meta().label_en.to_string()),
                            is_target,
                            trigger: None,
                            applied_action: applied_action.to_string(),
                        });
                    }
                    WorkerMsg::Shutdown => break,
                }
            }
        })
        .expect("spawn action worker thread")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats_shortcuts() {
        let (mods, key) = parse_shortcut_str("ctrl + shift + f12").unwrap();
        assert_eq!(mods, vec![Modifier::Ctrl, Modifier::Shift]);
        assert_eq!(key, "F12");
        assert_eq!(format_shortcut(&mods, &key), "Ctrl + Shift + F12");

        let (mods2, key2) = parse_shortcut_str("Win + Alt + PrintScreen").unwrap();
        assert_eq!(mods2, vec![Modifier::Alt, Modifier::Win]);
        assert_eq!(key2, "PrintScreen");
        assert_eq!(key_name_to_vk(&key2), Some(0x2C));
        assert_eq!(key_name_to_vk("F24"), Some(0x87));
        assert_eq!(key_name_to_vk("Apps"), Some(0x5D));
    }

    #[test]
    fn rejects_invalid_shortcuts_and_launch() {
        assert!(parse_shortcut_str("Ctrl + Shift").is_err());
        assert!(parse_shortcut_str("Ctrl + UnknownKeyXYZ").is_err());

        let bad_launch = Action::Launch {
            program: "  ".to_string(),
            args: String::new(),
        };
        assert!(bad_launch.validate().is_err());
    }

    #[test]
    fn action_json_roundtrip() {
        let actions = vec![
            Action::Passthrough,
            Action::Block,
            Action::Shortcut {
                modifiers: vec![Modifier::Ctrl, Modifier::Alt],
                key: "F15".to_string(),
            },
            Action::Mouse {
                action: MouseAction::WheelUp,
            },
            Action::Media {
                action: MediaAction::NextTrack,
            },
            Action::Launch {
                program: r"C:\Windows\notepad.exe".to_string(),
                args: "test.txt".to_string(),
            },
        ];
        for act in actions {
            let j = act.to_json();
            let parsed = Action::from_json(&j).unwrap();
            assert_eq!(parsed, act);
        }
    }

    #[test]
    fn gui_shortcut_keys_roundtrip_as_recordable_actions() {
        let cases = [
            (vec![Modifier::Ctrl], "D", 0x44, "Ctrl + D"),
            (vec![Modifier::Ctrl], "R", 0x52, "Ctrl + R"),
            (vec![Modifier::Ctrl], "T", 0x54, "Ctrl + T"),
            (vec![Modifier::Ctrl], "Enter", 0x0D, "Ctrl + Enter"),
            (vec![Modifier::Ctrl], "P", 0x50, "Ctrl + P"),
            (vec![Modifier::Ctrl], "Tab", 0x09, "Ctrl + Tab"),
            (
                vec![Modifier::Ctrl, Modifier::Shift],
                "Tab",
                0x09,
                "Ctrl + Shift + Tab",
            ),
            (vec![Modifier::Ctrl], "Backspace", 0x08, "Ctrl + Backspace"),
            (vec![Modifier::Ctrl], "K", 0x4B, "Ctrl + K"),
            (vec![Modifier::Ctrl], "S", 0x53, "Ctrl + S"),
            (vec![Modifier::Ctrl], "1", 0x31, "Ctrl + 1"),
            (vec![Modifier::Ctrl], "2", 0x32, "Ctrl + 2"),
            (vec![Modifier::Ctrl], "3", 0x33, "Ctrl + 3"),
        ];

        for (mods, key, expected_vk, expected_fmt) in cases {
            let act = Action::Shortcut {
                modifiers: mods.clone(),
                key: key.to_string(),
            };
            assert!(act.validate().is_ok(), "validate failed for {}", expected_fmt);
            assert_eq!(key_name_to_vk(key), Some(expected_vk));
            assert_eq!(format_shortcut(&mods, key), expected_fmt);
            let j = act.to_json();
            let parsed = Action::from_json(&j).unwrap();
            assert_eq!(parsed, act);
        }
    }
}
