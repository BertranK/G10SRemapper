//! G10S Pro BT 2.4G 지원 버튼 카탈로그 및 미지원 버튼 안내.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ButtonId {
    // Consumer (미번역 — 훅 불필요, Raw Input에서 직접 처리)
    ConsumerMic,
    ConsumerOk,

    // Consumer (Windows가 VK로 번역 — Consumer + Hook 상관 매칭)
    ConsumerBackShort,
    ConsumerBackLong,
    ConsumerPlayPause,
    ConsumerMute,
    ConsumerVolUp,
    ConsumerVolDown,

    // Keyboard (MI_02)
    KeyUp,
    KeyDown,
    KeyLeft,
    KeyRight,
    KeyPgUp,
    KeyPgDn,
    KeyDel,
    KeyMenu,

    // Mouse (MI_03&COL01)
    MouseLeft,
    MouseRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonChannel {
    ConsumerRaw,
    ConsumerVk,
    Keyboard,
    Mouse,
}

impl ButtonChannel {
    pub fn label_ko(self) -> &'static str {
        match self {
            ButtonChannel::ConsumerRaw => "Consumer (미번역)",
            ButtonChannel::ConsumerVk => "Consumer (VK 번역)",
            ButtonChannel::Keyboard => "Keyboard (MI_02)",
            ButtonChannel::Mouse => "Mouse (MI_03&COL01)",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            ButtonChannel::ConsumerRaw => "Consumer (Raw HID)",
            ButtonChannel::ConsumerVk => "Consumer (VK Translated)",
            ButtonChannel::Keyboard => "Keyboard (MI_02)",
            ButtonChannel::Mouse => "Mouse (MI_03&COL01)",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ButtonMeta {
    pub id: ButtonId,
    pub key: &'static str,
    pub label: &'static str,
    pub label_en: &'static str,
    pub channel: ButtonChannel,
    pub code_hint: &'static str,
    pub interface_hint: &'static str,
    pub hook_vks: &'static [u16],
    pub consumer_usages: &'static [u16],
    pub description: &'static str,
    pub description_en: &'static str,
}

pub const ALL_BUTTONS: &[ButtonMeta] = &[
    ButtonMeta {
        id: ButtonId::ConsumerMic,
        key: "consumer_mic",
        label: "마이크",
        label_en: "Mic (2.4G / BLE)",
        channel: ButtonChannel::ConsumerRaw,
        code_hint: "HID 0x00CF (BLE 0x0221 / VK 0xAA)",
        interface_hint: "MI_03&COL02",
        hook_vks: &[0xAA],
        consumer_usages: &[0x00CF, 0x0221],
        description: "2.4G는 미번역 HID(0x00CF), BLE는 0x0221/VK_BROWSER_SEARCH(0xAA) 누수 차단 지원",
        description_en: "2.4G uses raw HID (0x00CF); BLE blocks 0x0221 / VK_BROWSER_SEARCH (0xAA) leaks",
    },
    ButtonMeta {
        id: ButtonId::ConsumerOk,
        key: "consumer_ok",
        label: "OK (자이로 OFF)",
        label_en: "OK (Gyro OFF)",
        channel: ButtonChannel::ConsumerRaw,
        code_hint: "HID 0x0041",
        interface_hint: "MI_03&COL02",
        hook_vks: &[],
        consumer_usages: &[0x0041],
        description: "자이로 OFF 상태의 OK(Menu Pick) 버튼 — 미번역 HID Consumer 코드",
        description_en: "OK (Menu Pick) button with gyro mouse OFF — raw HID Consumer code",
    },
    ButtonMeta {
        id: ButtonId::ConsumerBackShort,
        key: "consumer_back_short",
        label: "뒤로가기 (짧게)",
        label_en: "Back (Short)",
        channel: ButtonChannel::ConsumerVk,
        code_hint: "HID 0x0224 / VK 0xA6",
        interface_hint: "MI_03&COL02",
        hook_vks: &[0xA6],
        consumer_usages: &[0x0224],
        description: "AC Back(짧게 누름) — 브라우저 뒤로 가기(VK_BROWSER_BACK)",
        description_en: "AC Back (short press) — Browser Back (VK_BROWSER_BACK)",
    },
    ButtonMeta {
        id: ButtonId::ConsumerBackLong,
        key: "consumer_back_long",
        label: "뒤로가기 (길게)",
        label_en: "Back (Long · Home)",
        channel: ButtonChannel::ConsumerVk,
        code_hint: "HID 0x0223 / VK 0xAC",
        interface_hint: "MI_03&COL02",
        hook_vks: &[0xAC],
        consumer_usages: &[0x0223],
        description: "AC Home(길게 누름) — 홈(VK_BROWSER_HOME)",
        description_en: "AC Home (long press) — Browser Home (VK_BROWSER_HOME)",
    },
    ButtonMeta {
        id: ButtonId::ConsumerPlayPause,
        key: "consumer_play_pause",
        label: "재생 / 일시정지",
        label_en: "Play / Pause",
        channel: ButtonChannel::ConsumerVk,
        code_hint: "HID 0x00CD / VK 0xB3",
        interface_hint: "MI_03&COL02",
        hook_vks: &[0xB3],
        consumer_usages: &[0x00CD],
        description: "미디어 재생/일시정지(VK_MEDIA_PLAY_PAUSE)",
        description_en: "Media Play/Pause (VK_MEDIA_PLAY_PAUSE)",
    },
    ButtonMeta {
        id: ButtonId::ConsumerMute,
        key: "consumer_mute",
        label: "음소거",
        label_en: "Mute",
        channel: ButtonChannel::ConsumerVk,
        code_hint: "HID 0x00E2 / VK 0xAD",
        interface_hint: "MI_03&COL02",
        hook_vks: &[0xAD],
        consumer_usages: &[0x00E2],
        description: "시스템 음소거(VK_VOLUME_MUTE)",
        description_en: "System Volume Mute (VK_VOLUME_MUTE)",
    },
    ButtonMeta {
        id: ButtonId::ConsumerVolUp,
        key: "consumer_vol_up",
        label: "볼륨 +",
        label_en: "Vol +",
        channel: ButtonChannel::ConsumerVk,
        code_hint: "HID 0x00E9 / VK 0xAF",
        interface_hint: "MI_03&COL02",
        hook_vks: &[0xAF],
        consumer_usages: &[0x00E9],
        description: "시스템 볼륨 높이기(VK_VOLUME_UP)",
        description_en: "System Volume Up (VK_VOLUME_UP)",
    },
    ButtonMeta {
        id: ButtonId::ConsumerVolDown,
        key: "consumer_vol_down",
        label: "볼륨 -",
        label_en: "Vol -",
        channel: ButtonChannel::ConsumerVk,
        code_hint: "HID 0x00EA / VK 0xAE",
        interface_hint: "MI_03&COL02",
        hook_vks: &[0xAE],
        consumer_usages: &[0x00EA],
        description: "시스템 볼륨 낮추기(VK_VOLUME_DOWN)",
        description_en: "System Volume Down (VK_VOLUME_DOWN)",
    },
    ButtonMeta {
        id: ButtonId::KeyUp,
        key: "key_up",
        label: "방향키 ↑",
        label_en: "Up Arrow ↑",
        channel: ButtonChannel::Keyboard,
        code_hint: "VK 0x26",
        interface_hint: "MI_02",
        hook_vks: &[0x26],
        consumer_usages: &[],
        description: "위 방향키(VK_UP)",
        description_en: "Up Arrow key (VK_UP)",
    },
    ButtonMeta {
        id: ButtonId::KeyDown,
        key: "key_down",
        label: "방향키 ↓",
        label_en: "Down Arrow ↓",
        channel: ButtonChannel::Keyboard,
        code_hint: "VK 0x28",
        interface_hint: "MI_02",
        hook_vks: &[0x28],
        consumer_usages: &[],
        description: "아래 방향키(VK_DOWN)",
        description_en: "Down Arrow key (VK_DOWN)",
    },
    ButtonMeta {
        id: ButtonId::KeyLeft,
        key: "key_left",
        label: "방향키 ←",
        label_en: "Left Arrow ←",
        channel: ButtonChannel::Keyboard,
        code_hint: "VK 0x25",
        interface_hint: "MI_02",
        hook_vks: &[0x25],
        consumer_usages: &[],
        description: "왼쪽 방향키(VK_LEFT)",
        description_en: "Left Arrow key (VK_LEFT)",
    },
    ButtonMeta {
        id: ButtonId::KeyRight,
        key: "key_right",
        label: "방향키 →",
        label_en: "Right Arrow →",
        channel: ButtonChannel::Keyboard,
        code_hint: "VK 0x27",
        interface_hint: "MI_02",
        hook_vks: &[0x27],
        consumer_usages: &[],
        description: "오른쪽 방향키(VK_RIGHT)",
        description_en: "Right Arrow key (VK_RIGHT)",
    },
    ButtonMeta {
        id: ButtonId::KeyPgUp,
        key: "key_pgup",
        label: "PgUp",
        label_en: "PgUp",
        channel: ButtonChannel::Keyboard,
        code_hint: "VK 0x21",
        interface_hint: "MI_02",
        hook_vks: &[0x21],
        consumer_usages: &[],
        description: "페이지 위(VK_PRIOR)",
        description_en: "Page Up key (VK_PRIOR)",
    },
    ButtonMeta {
        id: ButtonId::KeyPgDn,
        key: "key_pgdn",
        label: "PgDn",
        label_en: "PgDn",
        channel: ButtonChannel::Keyboard,
        code_hint: "VK 0x22",
        interface_hint: "MI_02",
        hook_vks: &[0x22],
        consumer_usages: &[],
        description: "페이지 아래(VK_NEXT)",
        description_en: "Page Down key (VK_NEXT)",
    },
    ButtonMeta {
        id: ButtonId::KeyDel,
        key: "key_del",
        label: "DEL / Backspace",
        label_en: "DEL / Backspace",
        channel: ButtonChannel::Keyboard,
        code_hint: "VK 0x08 / VK 0x2E",
        interface_hint: "MI_02",
        hook_vks: &[0x08, 0x2E],
        consumer_usages: &[],
        description: "G10S DEL 버튼(실제 전송 Backspace 0x08 및 Delete 0x2E 모두 지원)",
        description_en: "G10S DEL button (supports both Backspace 0x08 and Delete 0x2E)",
    },
    ButtonMeta {
        id: ButtonId::KeyMenu,
        key: "key_menu",
        label: "전구 / 메뉴",
        label_en: "Light / Menu",
        channel: ButtonChannel::Keyboard,
        code_hint: "VK 0x5D (Apps)",
        interface_hint: "MI_02",
        hook_vks: &[0x5D],
        consumer_usages: &[],
        description: "전구/메뉴 버튼(VK_APPS — 짧게 누름)",
        description_en: "Light/Menu button short press (VK_APPS)",
    },
    ButtonMeta {
        id: ButtonId::MouseLeft,
        key: "mouse_left",
        label: "OK (자이로 ON 좌클릭)",
        label_en: "OK (Gyro ON · Left Click)",
        channel: ButtonChannel::Mouse,
        code_hint: "Mouse Left",
        interface_hint: "MI_03&COL01",
        hook_vks: &[],
        consumer_usages: &[],
        description: "자이로 ON 상태의 OK(마우스 왼쪽 클릭)",
        description_en: "OK button while gyro mouse is ON (Mouse Left Click)",
    },
    ButtonMeta {
        id: ButtonId::MouseRight,
        key: "mouse_right",
        label: "뒤로가기 (자이로 ON 우클릭)",
        label_en: "Back (Gyro ON · Right Click)",
        channel: ButtonChannel::Mouse,
        code_hint: "Mouse Right",
        interface_hint: "MI_03&COL01",
        hook_vks: &[],
        consumer_usages: &[],
        description: "자이로 ON 상태의 뒤로가기(마우스 오른쪽 클릭)",
        description_en: "Back button while gyro mouse is ON (Mouse Right Click)",
    },
];

#[derive(Debug, Clone, Copy)]
pub struct UnsupportedButtonNote {
    pub key: &'static str,
    pub label: &'static str,
    pub label_en: &'static str,
    pub reason: &'static str,
    pub reason_en: &'static str,
}

pub const UNSUPPORTED_BUTTONS: &[UnsupportedButtonNote] = &[
    UnsupportedButtonNote {
        key: "unsupported_power",
        label: "전원 (IR)",
        label_en: "Power (IR)",
        reason: "적외선(IR) 전용 신호를 송출하므로 USB/2.4G HID 수신기로 PC에 신호가 전달되지 않습니다.",
        reason_en: "Transmits infrared (IR) only; no signal is sent to the PC via the USB/2.4G HID receiver.",
    },
    UnsupportedButtonNote {
        key: "unsupported_mouse_toggle",
        label: "마우스 토글 (커서 아이콘)",
        label_en: "Mouse Gyro Toggle",
        reason: "리모컨 내부 펌웨어에서 자이로 모드를 자체 전환하며 PC로 HID 버튼을 전송하지 않습니다.",
        reason_en: "Toggles air-mouse mode internally in the remote firmware without sending an HID button event.",
    },
    UnsupportedButtonNote {
        key: "unsupported_backlight_hold",
        label: "백라이트 (전구 길게 누르기)",
        label_en: "Backlight (Long-press Light)",
        reason: "리모컨 자체 LED 백라이트를 제어하는 내부 동작으로 PC로 별도 HID 이벤트가 오지 않습니다.",
        reason_en: "Controls the remote's internal LED backlight directly without sending a PC HID event.",
    },
];

impl ButtonId {
    pub fn meta(self) -> &'static ButtonMeta {
        ALL_BUTTONS
            .iter()
            .find(|m| m.id == self)
            .expect("all ButtonId variants exist in ALL_BUTTONS")
    }

    pub fn key(self) -> &'static str {
        self.meta().key
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        self.meta().label
    }

    pub fn from_key(key: &str) -> Option<Self> {
        ALL_BUTTONS.iter().find(|m| m.key == key).map(|m| m.id)
    }

    pub fn hook_vks(self) -> &'static [u16] {
        self.meta().hook_vks
    }
}

pub fn vk_to_button(vk: u16) -> Option<ButtonId> {
    match vk {
        0xAA => Some(ButtonId::ConsumerMic),
        0xA6 => Some(ButtonId::ConsumerBackShort),
        0xAC => Some(ButtonId::ConsumerBackLong),
        0xB3 => Some(ButtonId::ConsumerPlayPause),
        0xAD => Some(ButtonId::ConsumerMute),
        0xAF => Some(ButtonId::ConsumerVolUp),
        0xAE => Some(ButtonId::ConsumerVolDown),
        0x26 => Some(ButtonId::KeyUp),
        0x28 => Some(ButtonId::KeyDown),
        0x25 => Some(ButtonId::KeyLeft),
        0x27 => Some(ButtonId::KeyRight),
        0x21 => Some(ButtonId::KeyPgUp),
        0x22 => Some(ButtonId::KeyPgDn),
        0x08 | 0x2E => Some(ButtonId::KeyDel),
        0x5D => Some(ButtonId::KeyMenu),
        _ => None,
    }
}

pub fn consumer_usage_to_button(usage: u16) -> Option<ButtonId> {
    ALL_BUTTONS
        .iter()
        .find(|m| m.consumer_usages.contains(&usage))
        .map(|m| m.id)
}

/// Windows가 VK로 자동 번역하여 WH_KEYBOARD_LL로 올려보내는 Consumer Usage 목록.
pub fn consumer_usage_to_translated_vk(usage: u16) -> Option<u16> {
    match usage {
        0x0221 => Some(0xAA), // BLE 마이크 -> VK_BROWSER_SEARCH
        0x0224 => Some(0xA6), // VK_BROWSER_BACK
        0x0223 => Some(0xAC), // VK_BROWSER_HOME
        0x00CD => Some(0xB3), // VK_MEDIA_PLAY_PAUSE
        0x00E2 => Some(0xAD), // VK_VOLUME_MUTE
        0x00E9 => Some(0xAF), // VK_VOLUME_UP
        0x00EA => Some(0xAE), // VK_VOLUME_DOWN
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_button_keys_unique_and_roundtrip() {
        let mut seen = std::collections::HashSet::new();
        for meta in ALL_BUTTONS {
            assert!(seen.insert(meta.key), "duplicate button key: {}", meta.key);
            assert_eq!(ButtonId::from_key(meta.key), Some(meta.id));
        }
        assert_eq!(ALL_BUTTONS.len(), 18);
        assert_eq!(UNSUPPORTED_BUTTONS.len(), 3);
    }

    #[test]
    fn del_supports_both_backspace_and_delete() {
        assert_eq!(vk_to_button(0x08), Some(ButtonId::KeyDel));
        assert_eq!(vk_to_button(0x2E), Some(ButtonId::KeyDel));
        assert_eq!(ButtonId::KeyDel.hook_vks(), &[0x08, 0x2E]);
    }

    #[test]
    fn ble_mic_maps_vk_aa_while_24g_stays_raw() {
        assert_eq!(consumer_usage_to_translated_vk(0x00CF), None);
        assert_eq!(consumer_usage_to_translated_vk(0x0221), Some(0xAA));
        assert_eq!(vk_to_button(0xAA), Some(ButtonId::ConsumerMic));
        assert_eq!(ButtonId::ConsumerMic.hook_vks(), &[0xAA]);
    }
}
