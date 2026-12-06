//! HID Consumer Control(Usage Page 0x0C) 리포트 파서 및 누름/뗌 상태 추적.

use std::collections::{HashMap, HashSet};

/// HID Consumer Control raw 리포트에서 현재 눌린 16비트 Usage ID 목록을 추출한다.
///
/// G10S Pro BT 2.4G (`MI_03&COL02`) 실측 포맷:
/// - `02 cf 00` -> `[0x00CF]` (마이크)
/// - `02 41 00` -> `[0x0041]` (OK 자이로 OFF)
/// - `02 24 02` -> `[0x0224]` (뒤로가기 짧게)
/// - `02 23 02` -> `[0x0223]` (뒤로가기 길게)
/// - `02 cd 00` -> `[0x00CD]` (재생/일시정지)
/// - `02 e2 00` -> `[0x00E2]` (음소거)
/// - `02 e9 00` -> `[0x00E9]` (볼륨+)
/// - `02 ea 00` -> `[0x00EA]` (볼륨-)
/// - `02 00 00` -> `[]` (릴리즈 리포트)
pub fn parse_consumer_report(bytes: &[u8]) -> Option<Vec<u16>> {
    if bytes.is_empty() {
        return None;
    }

    let payload = if bytes.len() >= 3 && (bytes.len() - 1) % 2 == 0 {
        // Report ID(1바이트) + N개의 16비트 리틀엔디언 Usage ID (예: 3바이트, 5바이트)
        &bytes[1..]
    } else if bytes.len() % 2 == 0 {
        // Report ID 없이 16비트 Usage 쌍만 온 경우
        bytes
    } else {
        return None;
    };

    let mut usages = Vec::new();
    for chunk in payload.chunks_exact(2) {
        let u = u16::from_le_bytes([chunk[0], chunk[1]]);
        if u != 0 && !usages.contains(&u) {
            usages.push(u);
        }
    }
    Some(usages)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerTransition {
    pub pressed: Vec<u16>,
    pub released: Vec<u16>,
}

/// 장치(hDevice)별 직전 눌린 Consumer Usage 집합을 유지해
/// 누름(`pressed`)과 뗌(`released`, `02 00 00` 포함) 엣지를 산출한다.
#[derive(Debug, Default)]
pub struct ConsumerStateTracker {
    active_by_device: HashMap<usize, HashSet<u16>>,
}

impl ConsumerStateTracker {
    pub fn update(&mut self, device_handle: usize, current_usages: &[u16]) -> ConsumerTransition {
        let prev = self.active_by_device.entry(device_handle).or_default();
        let next: HashSet<u16> = current_usages.iter().copied().filter(|&u| u != 0).collect();

        let mut pressed = Vec::new();
        for &u in current_usages {
            if u != 0 && !prev.contains(&u) && !pressed.contains(&u) {
                pressed.push(u);
            }
        }

        let mut released: Vec<u16> = prev.iter().copied().filter(|u| !next.contains(u)).collect();
        released.sort_unstable();

        *prev = next;

        ConsumerTransition { pressed, released }
    }

    pub fn clear_device(&mut self, device_handle: usize) {
        self.active_by_device.remove(&device_handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_g10s_consumer_reports() {
        assert_eq!(parse_consumer_report(&[0x02, 0xCF, 0x00]), Some(vec![0x00CF]));
        assert_eq!(parse_consumer_report(&[0x02, 0x41, 0x00]), Some(vec![0x0041]));
        assert_eq!(parse_consumer_report(&[0x02, 0x24, 0x02]), Some(vec![0x0224]));
        assert_eq!(parse_consumer_report(&[0x02, 0x23, 0x02]), Some(vec![0x0223]));
        assert_eq!(parse_consumer_report(&[0x02, 0x21, 0x02]), Some(vec![0x0221]));
        assert_eq!(parse_consumer_report(&[0x02, 0x00, 0x00]), Some(vec![]));
        assert_eq!(
            parse_consumer_report(&[0x02, 0xE9, 0x00, 0xCD, 0x00]),
            Some(vec![0x00E9, 0x00CD])
        );
        assert_eq!(parse_consumer_report(&[0xCF, 0x00]), Some(vec![0x00CF]));
        assert_eq!(parse_consumer_report(&[]), None);
    }

    #[test]
    fn tracker_computes_press_and_release_edges() {
        let mut tracker = ConsumerStateTracker::default();
        let t1 = tracker.update(100, &[0x00CF]);
        assert_eq!(t1.pressed, vec![0x00CF]);
        assert!(t1.released.is_empty());

        // 홀드 중 반복 리포트 시 신규 pressed 없음
        let t2 = tracker.update(100, &[0x00CF]);
        assert!(t2.pressed.is_empty());
        assert!(t2.released.is_empty());

        // 02 00 00 릴리즈 리포트 시 해제 산출
        let t3 = tracker.update(100, &[]);
        assert!(t3.pressed.is_empty());
        assert_eq!(t3.released, vec![0x00CF]);
    }
}
