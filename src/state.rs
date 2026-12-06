//! 공유 런타임 상태, 락프리 훅 비트마스크, 핫리로드 및 실시간 모니터 링버퍼.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::actions::{Action, WorkerMsg};
use crate::buttons::ButtonId;
use crate::config::Config;
use crate::correlator::{Correlator, HookMouseButton};
use crate::device_match::{enumerate_raw_input_devices, EnumeratedDevice, VidPid};
use crate::json::JsonValue;

/// 훅 콜백에서 락 없이 0ms 즉시 통과 여부를 판단하기 위한 비트마스크.
pub struct ActiveHookMask {
    vk_bits: [AtomicU64; 4],
    mouse_left: AtomicBool,
    mouse_right: AtomicBool,
}

impl Default for ActiveHookMask {
    fn default() -> Self {
        Self::new()
    }
}

impl ActiveHookMask {
    pub fn new() -> Self {
        ActiveHookMask {
            vk_bits: [
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
            ],
            mouse_left: AtomicBool::new(false),
            mouse_right: AtomicBool::new(false),
        }
    }

    pub fn update_from_mappings(&self, mappings: &BTreeMap<ButtonId, Action>) {
        let mut bits = [0u64; 4];
        let mut left = false;
        let mut right = false;

        for (btn, act) in mappings {
            if act.is_passthrough() {
                continue;
            }
            for &vk in btn.hook_vks() {
                let idx = (vk as usize) / 64;
                let bit = (vk as usize) % 64;
                if idx < 4 {
                    bits[idx] |= 1u64 << bit;
                }
            }
            match btn {
                ButtonId::MouseLeft => left = true,
                ButtonId::MouseRight => right = true,
                _ => {}
            }
        }

        for (slot, val) in self.vk_bits.iter().zip(bits.iter()) {
            slot.store(*val, Ordering::Release);
        }
        self.mouse_left.store(left, Ordering::Release);
        self.mouse_right.store(right, Ordering::Release);
    }

    #[inline]
    pub fn contains_vk(&self, vk: u16) -> bool {
        let idx = (vk as usize) / 64;
        let bit = (vk as usize) % 64;
        if idx >= 4 {
            return false;
        }
        (self.vk_bits[idx].load(Ordering::Acquire) & (1u64 << bit)) != 0
    }

    #[inline]
    pub fn contains_mouse(&self, btn: HookMouseButton) -> bool {
        match btn {
            HookMouseButton::Left => self.mouse_left.load(Ordering::Acquire),
            HookMouseButton::Right => self.mouse_right.load(Ordering::Acquire),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MonitorEventEntry {
    pub seq: u64,
    pub timestamp: String,
    pub channel: String,
    pub raw_code: String,
    pub button_key: Option<String>,
    pub button_label: Option<String>,
    pub is_target: bool,
    pub applied_action: String,
}

impl MonitorEventEntry {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("seq", JsonValue::Number(self.seq as f64)),
            ("timestamp", JsonValue::String(self.timestamp.clone())),
            ("channel", JsonValue::String(self.channel.clone())),
            ("raw_code", JsonValue::String(self.raw_code.clone())),
            (
                "button_key",
                match &self.button_key {
                    Some(s) => JsonValue::String(s.clone()),
                    None => JsonValue::Null,
                },
            ),
            (
                "button_label",
                match &self.button_label {
                    Some(s) => JsonValue::String(s.clone()),
                    None => JsonValue::Null,
                },
            ),
            ("is_target", JsonValue::Bool(self.is_target)),
            (
                "applied_action",
                JsonValue::String(self.applied_action.clone()),
            ),
        ])
    }
}

#[derive(Debug, Default)]
pub struct EventRingBuffer {
    next_seq: u64,
    items: VecDeque<MonitorEventEntry>,
    last_detected_seq: u64,
    last_detected_button: Option<String>,
}

const MAX_MONITOR_EVENTS: usize = 200;

pub struct AppState {
    pub config: RwLock<Config>,
    pub active_mappings: RwLock<BTreeMap<ButtonId, Action>>,
    pub target_vid_pids: RwLock<Vec<VidPid>>,
    pub hook_mask: ActiveHookMask,
    pub paused: AtomicBool,
    pub recording_shortcut: AtomicBool,
    pub learn_mode: AtomicBool,
    pub device_cache_generation: AtomicU64,
    pub correlator: Correlator,
    pub worker_tx: Sender<WorkerMsg>,
    pub events: Mutex<EventRingBuffer>,
    pub devices: RwLock<Vec<EnumeratedDevice>>,
    pub auth_token: String,
    pub port: AtomicU32,
    pub shutdown: AtomicBool,
    pub tray_hwnd: AtomicU64,
    pub tray_refresh_msg: AtomicU32,
    pub config_path: Option<PathBuf>,
}

impl AppState {
    pub fn new(
        config: Config,
        config_path: Option<PathBuf>,
        auth_token: String,
        worker_tx: Sender<WorkerMsg>,
    ) -> Self {
        let mappings = config.active_mappings_map();
        let vid_pids = config.target_vid_pids();
        let hook_mask = ActiveHookMask::new();
        hook_mask.update_from_mappings(&mappings);
        let devices = enumerate_raw_input_devices(&vid_pids);

        AppState {
            config: RwLock::new(config),
            active_mappings: RwLock::new(mappings),
            target_vid_pids: RwLock::new(vid_pids),
            hook_mask,
            paused: AtomicBool::new(false),
            recording_shortcut: AtomicBool::new(false),
            learn_mode: AtomicBool::new(false),
            device_cache_generation: AtomicU64::new(1),
            correlator: Correlator::new(),
            worker_tx,
            events: Mutex::new(EventRingBuffer {
                next_seq: 1,
                items: VecDeque::with_capacity(MAX_MONITOR_EVENTS),
                last_detected_seq: 0,
                last_detected_button: None,
            }),
            devices: RwLock::new(devices),
            auth_token,
            port: AtomicU32::new(0),
            shutdown: AtomicBool::new(false),
            tray_hwnd: AtomicU64::new(0),
            tray_refresh_msg: AtomicU32::new(0),
            config_path,
        }
    }

    pub fn apply_config(&self, mut new_cfg: Config, persist: bool) -> Result<(), String> {
        new_cfg.validate_and_migrate()?;
        if persist {
            if let Some(path) = &self.config_path {
                new_cfg.save_atomic(path)?;
            }
        }
        let mappings = new_cfg.active_mappings_map();
        let vid_pids = new_cfg.target_vid_pids();
        let devices = enumerate_raw_input_devices(&vid_pids);

        *self.config.write().unwrap() = new_cfg;
        *self.active_mappings.write().unwrap() = mappings.clone();
        *self.target_vid_pids.write().unwrap() = vid_pids;
        *self.devices.write().unwrap() = devices;
        self.hook_mask.update_from_mappings(&mappings);
        self.device_cache_generation.fetch_add(1, Ordering::Release);
        self.notify_tray_refresh();
        Ok(())
    }

    pub fn refresh_devices(&self) {
        let targets = self.target_vid_pids.read().unwrap().clone();
        let list = enumerate_raw_input_devices(&targets);
        *self.devices.write().unwrap() = list;
        self.device_cache_generation.fetch_add(1, Ordering::Release);
    }

    pub fn get_mapped_action(&self, button: ButtonId) -> Option<Action> {
        let guard = self.active_mappings.read().unwrap();
        guard.get(&button).filter(|a| !a.is_passthrough()).cloned()
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
        self.correlator.clear_all();
        self.notify_tray_refresh();
    }

    pub fn is_recording(&self) -> bool {
        self.recording_shortcut.load(Ordering::Acquire)
    }

    pub fn set_recording(&self, recording: bool) {
        self.recording_shortcut.store(recording, Ordering::Release);
    }

    pub fn is_learn_mode(&self) -> bool {
        self.learn_mode.load(Ordering::Acquire)
    }

    pub fn set_learn_mode(&self, learn: bool) {
        self.learn_mode.store(learn, Ordering::Release);
    }

    pub fn record_event(&self, mut entry: MonitorEventEntry) {
        let mut guard = self.events.lock().unwrap();
        let seq = guard.next_seq;
        guard.next_seq += 1;
        entry.seq = seq;

        if entry.is_target {
            if let Some(ref bkey) = entry.button_key {
                guard.last_detected_seq = seq;
                guard.last_detected_button = Some(bkey.clone());
            }
        }

        if guard.items.len() >= MAX_MONITOR_EVENTS {
            guard.items.pop_front();
        }
        guard.items.push_back(entry);
    }

    pub fn record_detected_button(&self, button: ButtonId) {
        let mut guard = self.events.lock().unwrap();
        let seq = guard.next_seq;
        guard.next_seq += 1;
        guard.last_detected_seq = seq;
        guard.last_detected_button = Some(button.key().to_string());
    }

    pub fn events_since(&self, since_seq: u64) -> (Vec<MonitorEventEntry>, u64, Option<String>) {
        let guard = self.events.lock().unwrap();
        let items = guard
            .items
            .iter()
            .filter(|e| e.seq > since_seq)
            .cloned()
            .collect();
        (
            items,
            guard.last_detected_seq,
            guard.last_detected_button.clone(),
        )
    }

    pub fn clear_events(&self) {
        let mut guard = self.events.lock().unwrap();
        guard.items.clear();
    }

    pub fn notify_tray_refresh(&self) {
        let hwnd = self.tray_hwnd.load(Ordering::Acquire);
        let msg = self.tray_refresh_msg.load(Ordering::Acquire);
        if hwnd != 0 && msg != 0 {
            unsafe {
                crate::win32::PostMessageW(hwnd as crate::win32::HWND, msg, 0, 0);
            }
        }
    }
}

pub fn current_hms_ms() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = dur.as_secs();
    let ms = dur.subsec_millis();
    // 한국 표준시(+09:00) 표시용 근사 오프셋
    let kst_secs = (total_secs + 9 * 3600) % 86400;
    let h = kst_secs / 3600;
    let m = (kst_secs % 3600) / 60;
    let s = kst_secs % 60;
    format!("{:02}:{:02}:{:02}.{:03}", h, m, s, ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn hook_mask_reflects_mapping_add_and_revert_to_passthrough() {
        let (tx, _rx) = mpsc::channel();
        let state = AppState::new(Config::default(), None, "tok".to_string(), tx);

        // 초기 상태: 0ms 통과를 위해 모든 비트가 0이어야 함
        for meta in crate::buttons::ALL_BUTTONS {
            for &vk in meta.hook_vks {
                assert!(!state.hook_mask.contains_vk(vk));
            }
        }
        assert!(!state.hook_mask.contains_mouse(HookMouseButton::Left));
        assert!(!state.hook_mask.contains_mouse(HookMouseButton::Right));

        // GUI에서 DEL + 자이로 ON 우클릭 매핑 추가
        let mut cfg = state.config.read().unwrap().clone();
        cfg.active_profile_mut()
            .set_action(ButtonId::KeyDel, Action::Block)
            .unwrap();
        cfg.active_profile_mut()
            .set_action(
                ButtonId::MouseRight,
                Action::Shortcut {
                    modifiers: vec![],
                    key: "Esc".to_string(),
                },
            )
            .unwrap();
        state.apply_config(cfg.clone(), false).unwrap();

        assert!(state.hook_mask.contains_vk(0x08));
        assert!(state.hook_mask.contains_vk(0x2E));
        assert!(!state.hook_mask.contains_vk(0x26)); // 방향키는 여전히 미매핑 -> 0ms 통과
        assert!(state.hook_mask.contains_mouse(HookMouseButton::Right));
        assert!(!state.hook_mask.contains_mouse(HookMouseButton::Left));

        // 다시 원본 유지로 복구 -> 즉시 0ms 통과로 되돌아옴
        cfg.active_profile_mut()
            .set_action(ButtonId::KeyDel, Action::Passthrough)
            .unwrap();
        cfg.active_profile_mut()
            .set_action(ButtonId::MouseRight, Action::Passthrough)
            .unwrap();
        state.apply_config(cfg, false).unwrap();

        assert!(!state.hook_mask.contains_vk(0x08));
        assert!(!state.hook_mask.contains_vk(0x2E));
        assert!(!state.hook_mask.contains_mouse(HookMouseButton::Right));
    }
}
