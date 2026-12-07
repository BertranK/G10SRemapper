//! Raw Input ↔ 저수준 훅(WH_KEYBOARD_LL/WH_MOUSE_LL) 초단기 상관 매칭 엔진
//! 및 누름/뗌 차단 일관성 상태 머신.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HookMouseButton {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CorrKey {
    KeyDown(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchOutcome {
    Target,
    NonTarget,
    TimeoutFailOpen,
}

#[derive(Debug, Clone, Copy)]
struct RawEntry {
    key: CorrKey,
    is_target: bool,
    at: Instant,
    consumed: bool,
}

struct CorrInner {
    events: VecDeque<RawEntry>,
    target_consumer_held_vks: HashSet<u16>,
}

/// Raw Input 도착과 저수준 훅 콜백 간의 1~3ms 양방향 순서 역전을 처리하는 상관기.
pub struct Correlator {
    inner: Mutex<CorrInner>,
    cvar: Condvar,
}

const MAX_BUFFER_LEN: usize = 128;
const PRECEDING_WINDOW: Duration = Duration::from_millis(50);
const STALE_WINDOW: Duration = Duration::from_millis(150);

impl Default for Correlator {
    fn default() -> Self {
        Self::new()
    }
}

impl Correlator {
    pub fn new() -> Self {
        Correlator {
            inner: Mutex::new(CorrInner {
                events: VecDeque::with_capacity(MAX_BUFFER_LEN),
                target_consumer_held_vks: HashSet::new(),
            }),
            cvar: Condvar::new(),
        }
    }

    pub fn push_raw_event(&self, key: CorrKey, is_target: bool) {
        self.push_raw_event_at(key, is_target, Instant::now());
    }

    pub fn push_raw_event_at(&self, key: CorrKey, is_target: bool, now: Instant) {
        let mut guard = self.inner.lock().unwrap();
        Self::prune_old(&mut guard.events, now);
        if guard.events.len() >= MAX_BUFFER_LEN {
            guard.events.pop_front();
        }
        guard.events.push_back(RawEntry {
            key,
            is_target,
            at: now,
            consumed: false,
        });
        self.cvar.notify_all();
    }

    /// G10S Consumer 홀드 중 Windows 드라이버가 KEYDOWN 자동 반복을 생성할 때
    /// 릴리즈(`02 00 00`) 전까지 타깃 장치로 판별할 수 있게 상태를 등록/해제한다.
    pub fn set_target_consumer_held(&self, vk: u16, held: bool) {
        let mut guard = self.inner.lock().unwrap();
        if held {
            guard.target_consumer_held_vks.insert(vk);
        } else {
            guard.target_consumer_held_vks.remove(&vk);
        }
        self.cvar.notify_all();
    }

    pub fn clear_all(&self) {
        let mut guard = self.inner.lock().unwrap();
        guard.events.clear();
        guard.target_consumer_held_vks.clear();
    }

    pub fn match_event(&self, key: CorrKey, timeout: Duration) -> MatchOutcome {
        let start = Instant::now();
        let deadline = start + timeout;
        let mut guard = self.inner.lock().unwrap();

        loop {
            let now = Instant::now();
            if let Some(is_target) = Self::try_consume_match(&mut guard, key, now) {
                return if is_target {
                    MatchOutcome::Target
                } else {
                    MatchOutcome::NonTarget
                };
            }

            // Consumer 키 홀드 반복 중이고 비대상 이벤트가 없다면 타깃으로 판별
            let CorrKey::KeyDown(vk) = key;
            if guard.target_consumer_held_vks.contains(&vk) {
                return MatchOutcome::Target;
            }

            if now >= deadline {
                return MatchOutcome::TimeoutFailOpen;
            }
            let remaining = deadline.saturating_duration_since(now);
            let (next_guard, wait_res) = self.cvar.wait_timeout(guard, remaining).unwrap();
            guard = next_guard;
            if wait_res.timed_out() {
                let end_now = Instant::now();
                if let Some(is_target) = Self::try_consume_match(&mut guard, key, end_now) {
                    return if is_target {
                        MatchOutcome::Target
                    } else {
                        MatchOutcome::NonTarget
                    };
                }
                return MatchOutcome::TimeoutFailOpen;
            }
        }
    }

    fn prune_old(events: &mut VecDeque<RawEntry>, now: Instant) {
        while let Some(front) = events.front() {
            if now.saturating_duration_since(front.at) > STALE_WINDOW {
                events.pop_front();
            } else {
                break;
            }
        }
    }

    fn try_consume_match(inner: &mut CorrInner, key: CorrKey, now: Instant) -> Option<bool> {
        Self::prune_old(&mut inner.events, now);
        for entry in inner.events.iter_mut() {
            if !entry.consumed
                && entry.key == key
                && now.saturating_duration_since(entry.at) <= PRECEDING_WINDOW
            {
                entry.consumed = true;
                return Some(entry.is_target);
            }
        }
        None
    }
}

/// 훅 스레드 단독 소유(lock 불필요): 눌림을 삼킨 키/마우스 버튼의 뗌까지 일관되게 정리한다.
#[derive(Debug, Default)]
pub struct SuppressionState {
    suppressed_vks: HashMap<u16, Instant>,
    suppressed_mouse_left: Option<Instant>,
    suppressed_mouse_right: Option<Instant>,
}

impl SuppressionState {
    pub fn record_key_down_suppressed(&mut self, vk: u16) {
        self.record_key_down_suppressed_at(vk, Instant::now());
    }

    pub fn record_key_down_suppressed_at(&mut self, vk: u16, at: Instant) {
        self.suppressed_vks.insert(vk, at);
    }

    pub fn take_key_up_suppressed(&mut self, vk: u16) -> bool {
        self.suppressed_vks.remove(&vk).is_some()
    }

    pub fn record_mouse_down_suppressed(&mut self, btn: HookMouseButton) {
        self.record_mouse_down_suppressed_at(btn, Instant::now());
    }

    pub fn record_mouse_down_suppressed_at(&mut self, btn: HookMouseButton, at: Instant) {
        match btn {
            HookMouseButton::Left => self.suppressed_mouse_left = Some(at),
            HookMouseButton::Right => self.suppressed_mouse_right = Some(at),
        }
    }

    pub fn take_mouse_up_suppressed(&mut self, btn: HookMouseButton) -> bool {
        match btn {
            HookMouseButton::Left => self.suppressed_mouse_left.take().is_some(),
            HookMouseButton::Right => self.suppressed_mouse_right.take().is_some(),
        }
    }

    pub fn has_suppressed_keys(&mut self, max_age: Duration) -> bool {
        self.has_suppressed_keys_at(max_age, Instant::now())
    }

    pub fn has_suppressed_keys_at(&mut self, max_age: Duration, now: Instant) -> bool {
        self.suppressed_vks
            .retain(|_, at| now.saturating_duration_since(*at) <= max_age);
        !self.suppressed_vks.is_empty()
    }

    pub fn has_suppressed_mouse(&mut self, max_age: Duration) -> bool {
        self.has_suppressed_mouse_at(max_age, Instant::now())
    }

    pub fn has_suppressed_mouse_at(&mut self, max_age: Duration, now: Instant) -> bool {
        if let Some(at) = self.suppressed_mouse_left {
            if now.saturating_duration_since(at) > max_age {
                self.suppressed_mouse_left = None;
            }
        }
        if let Some(at) = self.suppressed_mouse_right {
            if now.saturating_duration_since(at) > max_age {
                self.suppressed_mouse_right = None;
            }
        }
        self.suppressed_mouse_left.is_some() || self.suppressed_mouse_right.is_some()
    }

    pub fn clear_keys(&mut self) {
        self.suppressed_vks.clear();
    }

    pub fn clear_mouse(&mut self) {
        self.suppressed_mouse_left = None;
        self.suppressed_mouse_right = None;
    }

    pub fn clear(&mut self) {
        self.clear_keys();
        self.clear_mouse();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn matches_when_raw_arrives_before_hook() {
        let corr = Correlator::new();
        corr.push_raw_event(CorrKey::KeyDown(0x26), true);
        let outcome = corr.match_event(CorrKey::KeyDown(0x26), Duration::from_millis(8));
        assert_eq!(outcome, MatchOutcome::Target);
    }

    #[test]
    fn matches_when_raw_arrives_shortly_after_hook() {
        let corr = Arc::new(Correlator::new());
        let corr2 = Arc::clone(&corr);
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(2));
            corr2.push_raw_event(CorrKey::KeyDown(0x28), false);
        });
        let outcome = corr.match_event(CorrKey::KeyDown(0x28), Duration::from_millis(20));
        handle.join().unwrap();
        assert_eq!(outcome, MatchOutcome::NonTarget);
    }

    #[test]
    fn fail_open_on_timeout() {
        let corr = Correlator::new();
        let outcome = corr.match_event(CorrKey::KeyDown(0x25), Duration::from_millis(3));
        assert_eq!(outcome, MatchOutcome::TimeoutFailOpen);
    }

    #[test]
    fn suppression_pairs_keydown_keyup_and_rbutton_down_up() {
        let mut st = SuppressionState::default();
        st.record_key_down_suppressed(0x2E);
        assert!(st.take_key_up_suppressed(0x2E));
        assert!(!st.take_key_up_suppressed(0x2E));

        st.record_mouse_down_suppressed(HookMouseButton::Right);
        assert!(st.take_mouse_up_suppressed(HookMouseButton::Right));
        assert!(!st.take_mouse_up_suppressed(HookMouseButton::Right));
    }

    #[test]
    fn has_suppressed_mouse_tracks_down_held_up_and_expiry() {
        let mut st = SuppressionState::default();
        let max_age = Duration::from_millis(1500);
        let t0 = Instant::now();

        assert!(!st.has_suppressed_mouse_at(max_age, t0));
        st.record_mouse_down_suppressed_at(HookMouseButton::Right, t0);
        assert!(st.has_suppressed_mouse_at(max_age, t0));
        // 누른 채 유지 중(500ms) -> 훅 유지 필요
        assert!(st.has_suppressed_mouse_at(max_age, t0 + Duration::from_millis(500)));
        // UP 이벤트 소비 -> 즉시 해제
        assert!(st.take_mouse_up_suppressed(HookMouseButton::Right));
        assert!(!st.has_suppressed_mouse_at(max_age, t0 + Duration::from_millis(505)));

        // 1500ms 안전 상한 초과 시 stale 엔트리 자동 정리
        st.record_mouse_down_suppressed_at(HookMouseButton::Left, t0);
        assert!(st.has_suppressed_mouse_at(max_age, t0 + Duration::from_millis(1500)));
        assert!(!st.has_suppressed_mouse_at(max_age, t0 + Duration::from_millis(1501)));
        assert!(!st.take_mouse_up_suppressed(HookMouseButton::Left));
    }

    #[test]
    fn has_suppressed_keys_tracks_down_held_up_and_expiry() {
        let mut st = SuppressionState::default();
        let max_age = Duration::from_millis(1500);
        let t0 = Instant::now();

        assert!(!st.has_suppressed_keys_at(max_age, t0));
        st.record_key_down_suppressed_at(0x5D, t0);
        assert!(st.has_suppressed_keys_at(max_age, t0 + Duration::from_millis(400)));
        assert!(st.take_key_up_suppressed(0x5D));
        assert!(!st.has_suppressed_keys_at(max_age, t0 + Duration::from_millis(410)));

        st.record_key_down_suppressed_at(0xA6, t0);
        assert!(!st.has_suppressed_keys_at(max_age, t0 + Duration::from_millis(1501)));
        assert!(!st.take_key_up_suppressed(0xA6));
    }

    #[test]
    fn matches_within_widened_preceding_window() {
        let corr = Correlator::new();
        if let Some(past) = Instant::now().checked_sub(Duration::from_millis(35)) {
            corr.push_raw_event_at(CorrKey::KeyDown(0xA6), true, past);
            let outcome = corr.match_event(CorrKey::KeyDown(0xA6), Duration::from_millis(10));
            assert_eq!(outcome, MatchOutcome::Target);
        }
    }
}
