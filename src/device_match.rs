//! VID/PID 디바이스 경로 파싱 및 Raw Input 장치 열거.

use crate::win32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VidPid {
    pub vid: u16,
    pub pid: u16,
}

impl VidPid {
    pub const DEFAULT_G10S: VidPid = VidPid {
        vid: 0x1915,
        pid: 0x1025,
    };

    pub fn parse_hex_pair(s: &str) -> Result<Self, String> {
        let trimmed = s.trim();
        let (v_str, p_str) = trimmed
            .split_once(':')
            .or_else(|| trimmed.split_once('&'))
            .or_else(|| trimmed.split_once('/'))
            .ok_or_else(|| format!("Invalid VID:PID format (e.g. 1915:1025): '{}'", s))?;

        let v_clean = v_str
            .trim()
            .trim_start_matches("0x")
            .trim_start_matches("0X")
            .trim_start_matches("VID_")
            .trim_start_matches("vid_")
            .trim_start_matches("VID&")
            .trim_start_matches("vid&");
        let p_clean = p_str
            .trim()
            .trim_start_matches("0x")
            .trim_start_matches("0X")
            .trim_start_matches("PID_")
            .trim_start_matches("pid_")
            .trim_start_matches("PID&")
            .trim_start_matches("pid&");

        let vid = parse_lower16_hex(v_clean)
            .ok_or_else(|| format!("Invalid VID hex: '{}'", v_str))?;
        let pid = parse_lower16_hex(p_clean)
            .ok_or_else(|| format!("Invalid PID hex: '{}'", p_str))?;

        Ok(VidPid { vid, pid })
    }

    pub fn format_colon(&self) -> String {
        format!("{:04X}:{:04X}", self.vid, self.pid)
    }

    pub fn format_usb(&self) -> String {
        format!("VID_{:04X}&PID_{:04X}", self.vid, self.pid)
    }
}

fn parse_lower16_hex(hex_str: &str) -> Option<u16> {
    if hex_str.is_empty() || !hex_str.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let slice = if hex_str.len() > 4 {
        &hex_str[hex_str.len() - 4..]
    } else {
        hex_str
    };
    u16::from_str_radix(slice, 16).ok()
}

/// USB(`vid_1915&pid_1025`)와 BLE(`vid&01620a_pid&0407` 등 prefix 포함) 형식에서
/// 하위 16비트 VID/PID를 추출한다.
pub fn extract_vid_pid_from_path(path: &str) -> Option<VidPid> {
    let lower = path.to_ascii_lowercase();
    let vid = find_id_lower16(&lower, "vid")?;
    let pid = find_id_lower16(&lower, "pid")?;
    Some(VidPid { vid, pid })
}

fn find_id_lower16(lower: &str, key: &str) -> Option<u16> {
    let bytes = lower.as_bytes();
    let kbytes = key.as_bytes();
    let mut i = 0;
    while i + kbytes.len() < bytes.len() {
        if &bytes[i..i + kbytes.len()] == kbytes {
            // 앞 문자가 영숫자이면 오탐지 방지 (예: invalid...)
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            let sep = bytes[i + kbytes.len()];
            if prev_ok && (sep == b'_' || sep == b'&') {
                let hex_start = i + kbytes.len() + 1;
                let mut hex_end = hex_start;
                while hex_end < bytes.len() && bytes[hex_end].is_ascii_hexdigit() {
                    hex_end += 1;
                }
                if hex_end > hex_start {
                    let token = &lower[hex_start..hex_end];
                    if let Some(val) = parse_lower16_hex(token) {
                        return Some(val);
                    }
                }
            }
        }
        i += 1;
    }
    None
}

pub fn matches_target(path: &str, hid_vid_pid: Option<VidPid>, targets: &[VidPid]) -> bool {
    if let Some(vp) = extract_vid_pid_from_path(path) {
        if targets.contains(&vp) {
            return true;
        }
    }
    if let Some(vp) = hid_vid_pid {
        if targets.contains(&vp) {
            return true;
        }
    }
    false
}

pub fn classify_transport(path: &str) -> &'static str {
    let upper = path.to_ascii_uppercase();
    if upper.contains("BTHLE") || upper.contains("VID&") {
        "BLE"
    } else if upper.contains("VID_") {
        "USB"
    } else {
        "HID"
    }
}

pub fn extract_interface_hint(path: &str) -> String {
    let upper = path.to_ascii_uppercase();
    let mut parts = Vec::new();
    for marker in ["MI_", "COL"] {
        if let Some(idx) = upper.find(marker) {
            let rest = &upper[idx..];
            let end = rest
                .find(|c: char| c == '&' || c == '#' || c == '\\')
                .unwrap_or(rest.len());
            parts.push(rest[..end].to_string());
        }
    }
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join("&")
    }
}

#[derive(Debug, Clone)]
pub struct EnumeratedDevice {
    pub handle: usize,
    pub device_type: &'static str,
    pub path: String,
    pub vid_pid: Option<VidPid>,
    pub transport: &'static str,
    pub interface_hint: String,
    pub usage_page: Option<u16>,
    pub usage: Option<u16>,
    pub is_target: bool,
}

pub fn enumerate_raw_input_devices(targets: &[VidPid]) -> Vec<EnumeratedDevice> {
    let raw_list = win32::get_raw_input_device_list();
    let mut out = Vec::with_capacity(raw_list.len());

    for item in raw_list {
        let path = win32::get_raw_input_device_name(item.h_device).unwrap_or_default();
        let dev_info = win32::get_raw_input_device_info(item.h_device);

        let mut hid_vp = None;
        let mut usage_page = None;
        let mut usage = None;

        if let Some(info) = dev_info {
            if info.dw_type == win32::RIM_TYPEHID {
                unsafe {
                    let h = info.data.hid;
                    if h.dw_vendor_id != 0 || h.dw_product_id != 0 {
                        hid_vp = Some(VidPid {
                            vid: (h.dw_vendor_id & 0xFFFF) as u16,
                            pid: (h.dw_product_id & 0xFFFF) as u16,
                        });
                    }
                    usage_page = Some(h.us_usage_page);
                    usage = Some(h.us_usage);
                }
            } else if info.dw_type == win32::RIM_TYPEKEYBOARD {
                usage_page = Some(0x01);
                usage = Some(0x06);
            } else if info.dw_type == win32::RIM_TYPEMOUSE {
                usage_page = Some(0x01);
                usage = Some(0x02);
            }
        }

        let device_type = match item.dw_type {
            win32::RIM_TYPEMOUSE => "Mouse",
            win32::RIM_TYPEKEYBOARD => "Keyboard",
            win32::RIM_TYPEHID => "HID",
            _ => "Other",
        };

        let vid_pid = extract_vid_pid_from_path(&path).or(hid_vp);
        let is_target = matches_target(&path, hid_vp, targets);
        let transport = classify_transport(&path);
        let interface_hint = extract_interface_hint(&path);

        out.push(EnumeratedDevice {
            handle: item.h_device as usize,
            device_type,
            path,
            vid_pid,
            transport,
            interface_hint,
            usage_page,
            usage,
            is_target,
        });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_usb_paths() {
        let p = r"\\?\HID#VID_1915&PID_1025&MI_03&Col02#8&1fd34d0c&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let vp = extract_vid_pid_from_path(p).unwrap();
        assert_eq!(vp, VidPid::DEFAULT_G10S);
        assert!(matches_target(p, None, &[VidPid::DEFAULT_G10S]));
        assert_eq!(classify_transport(p), "USB");
        assert_eq!(extract_interface_hint(p), "MI_03&COL02");
    }

    #[test]
    fn parses_ble_prefixed_paths() {
        let p1 = r"\\?\HID#{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&01620a_PID&0407&Col02#9&abc";
        let vp1 = extract_vid_pid_from_path(p1).unwrap();
        assert_eq!(
            vp1,
            VidPid {
                vid: 0x620a,
                pid: 0x0407
            }
        );
        assert_eq!(classify_transport(p1), "BLE");

        let p2 = r"\\?\HID#BTHLEDEVICE#VID&021915_PID&1025#8&1234";
        let vp2 = extract_vid_pid_from_path(p2).unwrap();
        assert_eq!(vp2, VidPid::DEFAULT_G10S);
        assert!(matches_target(p2, None, &[VidPid::DEFAULT_G10S]));
    }

    #[test]
    fn rejects_non_matching_or_malformed() {
        let other = r"\\?\HID#VID_046D&PID_C52B&MI_00#7&1234";
        assert!(!matches_target(other, None, &[VidPid::DEFAULT_G10S]));
        assert_eq!(extract_vid_pid_from_path("invalid_device_path"), None);
    }

    #[test]
    fn parses_vid_pid_strings() {
        assert_eq!(
            VidPid::parse_hex_pair("1915:1025").unwrap(),
            VidPid::DEFAULT_G10S
        );
        assert_eq!(
            VidPid::parse_hex_pair("vid_1915&pid_1025").unwrap(),
            VidPid::DEFAULT_G10S
        );
        assert_eq!(
            VidPid::parse_hex_pair("021915:001025").unwrap(),
            VidPid::DEFAULT_G10S
        );
        assert!(VidPid::parse_hex_pair("1915").is_err());
    }
}
