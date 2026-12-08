//! 공유 런타임 상태, 락프리 훅 비트마스크, 핫리로드 및 실시간 모니터 링버퍼.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Condvar, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::actions::WorkerMsg;
use crate::buttons::{ButtonChannel, ButtonId};
use crate::config::Config;
use crate::correlator::{Correlator, HookMouseButton};
use crate::device_match::{enumerate_raw_input_devices, EnumeratedDevice, VidPid};
use crate::json::JsonValue;
use crate::trigger_engine::{ButtonTriggers, TimingConfig, TriggerEngine};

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

    pub fn update_from_triggers(&self, triggers: &BTreeMap<ButtonId, ButtonTriggers>) {
        self.update_from_triggers_with_isolation(triggers, false);
    }

    pub fn update_from_triggers_with_isolation(
        &self,
        triggers: &BTreeMap<ButtonId, ButtonTriggers>,
        mi02_winusb_active: bool,
    ) {
        let mut bits = [0u64; 4];
        let mut left = false;
        let mut right = false;

        for (btn, tr) in triggers {
            if !tr.has_any() {
                continue;
            }
            if !(mi02_winusb_active && btn.meta().channel == ButtonChannel::Keyboard) {
                for &vk in btn.hook_vks() {
                    let idx = (vk as usize) / 64;
                    let bit = (vk as usize) % 64;
                    if idx < 4 {
                        bits[idx] |= 1u64 << bit;
                    }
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

    #[inline]
    pub fn any_vk(&self) -> bool {
        self.vk_bits
            .iter()
            .any(|slot| slot.load(Ordering::Acquire) != 0)
    }

    #[inline]
    pub fn any_mouse(&self) -> bool {
        self.mouse_left.load(Ordering::Acquire) || self.mouse_right.load(Ordering::Acquire)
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
    pub trigger: Option<String>,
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
                "trigger",
                match &self.trigger {
                    Some(s) => JsonValue::String(s.clone()),
                    None => JsonValue::Null,
                },
            ),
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
const RECORDING_TIMEOUT_MS: u64 = 30_000;
const LEARN_HEARTBEAT_TIMEOUT_MS: u64 = 25_000;

static MONOTONIC_EPOCH: OnceLock<Instant> = OnceLock::new();

pub fn monotonic_ms() -> u64 {
    let base = MONOTONIC_EPOCH.get_or_init(Instant::now);
    (base.elapsed().as_millis() as u64).max(1)
}

pub struct AppState {
    pub config: RwLock<Config>,
    pub active_triggers: RwLock<BTreeMap<ButtonId, ButtonTriggers>>,
    pub double_press_ms: AtomicU32,
    pub long_press_ms: AtomicU32,
    pub trigger_engine: TriggerEngine,
    pub target_vid_pids: RwLock<Vec<VidPid>>,
    pub hook_mask: ActiveHookMask,
    pub paused: AtomicBool,
    pub recording_shortcut: AtomicBool,
    pub learn_mode: AtomicBool,
    pub recording_started_ms: AtomicU64,
    pub learn_last_heartbeat_ms: AtomicU64,
    pub device_cache_generation: AtomicU64,
    pub state_version: AtomicU64,
    pub hook_thread_id: AtomicU32,
    pub raw_hwnd: AtomicU64,
    pub last_active_mouse_is_target: AtomicBool,
    target_key_down_ms: Box<[AtomicU64; 256]>,
    target_mouse_down_ms: [AtomicU64; 2],
    pub correlator: Correlator,
    pub worker_tx: Sender<WorkerMsg>,
    pub events: Mutex<EventRingBuffer>,
    pub events_cvar: Condvar,
    pub devices: RwLock<Vec<EnumeratedDevice>>,
    pub auth_token: String,
    pub port: AtomicU32,
    pub shutdown: AtomicBool,
    pub tray_hwnd: AtomicU64,
    pub tray_refresh_msg: AtomicU32,
    pub config_path: Option<PathBuf>,
    pub mi02_winusb_active: AtomicBool,
    pub mi02_usb_present: AtomicBool,
    pub mi02_winusb_path: RwLock<Option<String>>,
    pub mi02_rescan_event: AtomicU64,
    pub mi02_op_in_progress: AtomicBool,
    pub mi02_io_paused: AtomicBool,
}

impl AppState {
    pub fn new(
        config: Config,
        config_path: Option<PathBuf>,
        auth_token: String,
        worker_tx: Sender<WorkerMsg>,
    ) -> Self {
        let triggers = config.active_triggers_map();
        let timing = config.timing_config();
        let vid_pids = config.target_vid_pids();
        let hook_mask = ActiveHookMask::new();
        hook_mask.update_from_triggers(&triggers);
        let devices = enumerate_raw_input_devices(&vid_pids);
        let mi02_present = crate::winusb_mi02::has_target_mi02_usb_node(&vid_pids);

        AppState {
            config: RwLock::new(config),
            active_triggers: RwLock::new(triggers),
            double_press_ms: AtomicU32::new(timing.double_press_ms),
            long_press_ms: AtomicU32::new(timing.long_press_ms),
            trigger_engine: TriggerEngine::new(),
            target_vid_pids: RwLock::new(vid_pids),
            hook_mask,
            paused: AtomicBool::new(false),
            recording_shortcut: AtomicBool::new(false),
            learn_mode: AtomicBool::new(false),
            recording_started_ms: AtomicU64::new(0),
            learn_last_heartbeat_ms: AtomicU64::new(0),
            device_cache_generation: AtomicU64::new(1),
            state_version: AtomicU64::new(1),
            hook_thread_id: AtomicU32::new(0),
            raw_hwnd: AtomicU64::new(0),
            last_active_mouse_is_target: AtomicBool::new(false),
            target_key_down_ms: Box::new(std::array::from_fn(|_| AtomicU64::new(0))),
            target_mouse_down_ms: [AtomicU64::new(0), AtomicU64::new(0)],
            correlator: Correlator::new(),
            worker_tx,
            events: Mutex::new(EventRingBuffer {
                next_seq: 1,
                items: VecDeque::with_capacity(MAX_MONITOR_EVENTS),
                last_detected_seq: 0,
                last_detected_button: None,
            }),
            events_cvar: Condvar::new(),
            devices: RwLock::new(devices),
            auth_token,
            port: AtomicU32::new(0),
            shutdown: AtomicBool::new(false),
            tray_hwnd: AtomicU64::new(0),
            tray_refresh_msg: AtomicU32::new(0),
            config_path,
            mi02_winusb_active: AtomicBool::new(false),
            mi02_usb_present: AtomicBool::new(mi02_present),
            mi02_winusb_path: RwLock::new(None),
            mi02_rescan_event: AtomicU64::new(0),
            mi02_op_in_progress: AtomicBool::new(false),
            mi02_io_paused: AtomicBool::new(false),
        }
    }

    #[inline]
    pub fn is_mi02_winusb_active(&self) -> bool {
        self.mi02_winusb_active.load(Ordering::Acquire)
    }

    pub fn set_mi02_winusb_active(&self, active: bool, path: Option<String>) {
        let path_changed = {
            let mut p_guard = self.mi02_winusb_path.write().unwrap();
            let changed = *p_guard != path;
            *p_guard = path;
            changed
        };
        if active {
            self.mi02_usb_present.store(true, Ordering::Release);
        }
        let prev = self.mi02_winusb_active.swap(active, Ordering::AcqRel);
        let triggers = self.active_triggers.read().unwrap().clone();
        self.hook_mask
            .update_from_triggers_with_isolation(&triggers, active);
        if prev != active || path_changed {
            self.notify_hook_sync();
            self.bump_state_version();
        }
    }

    pub fn mi02_isolation_state(&self) -> &'static str {
        if self.is_mi02_winusb_active() {
            "winusb_active"
        } else if self.mi02_usb_present.load(Ordering::Acquire) {
            "hid_shared"
        } else {
            "disconnected"
        }
    }

    pub fn refresh_mi02_presence(&self) {
        let present = if self.is_mi02_winusb_active() {
            true
        } else {
            let targets = self.target_vid_pids.read().unwrap().clone();
            crate::winusb_mi02::has_target_mi02_usb_node(&targets)
        };
        self.mi02_usb_present.store(present, Ordering::Release);
    }

    pub fn set_mi02_rescan_event(&self, handle: usize) {
        self.mi02_rescan_event
            .store(handle as u64, Ordering::Release);
    }

    pub fn is_mi02_io_paused(&self) -> bool {
        self.mi02_io_paused.load(Ordering::Acquire)
    }

    pub fn set_mi02_io_paused(&self, paused: bool) {
        self.mi02_io_paused.store(paused, Ordering::Release);
        self.notify_winusb_rescan();
    }

    pub fn notify_winusb_rescan(&self) {
        let h = self.mi02_rescan_event.load(Ordering::Acquire);
        if h != 0 {
            unsafe {
                crate::win32::SetEvent(h as crate::win32::HANDLE);
            }
        }
    }

    pub fn bump_state_version(&self) {
        self.state_version.fetch_add(1, Ordering::Release);
        self.events_cvar.notify_all();
    }

    pub fn notify_hook_sync(&self) {
        let tid = self.hook_thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                crate::win32::PostThreadMessageW(tid, crate::hook_engine::WM_HOOK_SYNC, 0, 0);
            }
        }
    }

    pub fn notify_raw_prewarm(&self) {
        let hwnd = self.raw_hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            unsafe {
                crate::win32::PostMessageW(
                    hwnd as crate::win32::HWND,
                    crate::raw_input::WM_RAW_PREWARM,
                    0,
                    0,
                );
            }
        }
    }

    #[inline]
    pub fn set_last_active_mouse_is_target(&self, is_target: bool) {
        self.last_active_mouse_is_target
            .store(is_target, Ordering::Release);
    }

    #[inline]
    pub fn last_active_mouse_is_target(&self) -> bool {
        self.last_active_mouse_is_target.load(Ordering::Acquire)
    }

    pub fn mark_target_key_down(&self, vk: u16) {
        self.mark_target_key_down_at(vk, monotonic_ms());
    }

    pub fn mark_target_key_down_at(&self, vk: u16, now_ms: u64) {
        let idx = vk as usize;
        if idx < self.target_key_down_ms.len() {
            self.target_key_down_ms[idx].store(now_ms.max(1), Ordering::Release);
        }
    }

    pub fn take_target_key_down(&self, vk: u16, max_age_ms: u64) -> bool {
        self.take_target_key_down_at(vk, max_age_ms, monotonic_ms())
    }

    pub fn take_target_key_down_at(&self, vk: u16, max_age_ms: u64, now_ms: u64) -> bool {
        let idx = vk as usize;
        if idx >= self.target_key_down_ms.len() {
            return false;
        }
        let ts = self.target_key_down_ms[idx].swap(0, Ordering::AcqRel);
        ts != 0 && now_ms.saturating_sub(ts) <= max_age_ms
    }

    pub fn has_recent_target_key_down(&self, max_age_ms: u64) -> bool {
        self.has_recent_target_key_down_at(max_age_ms, monotonic_ms())
    }

    pub fn has_recent_target_key_down_at(&self, max_age_ms: u64, now_ms: u64) -> bool {
        for slot in self.target_key_down_ms.iter() {
            let ts = slot.load(Ordering::Acquire);
            if ts != 0 {
                if now_ms.saturating_sub(ts) <= max_age_ms {
                    return true;
                }
                let _ = slot.compare_exchange(ts, 0, Ordering::AcqRel, Ordering::Acquire);
            }
        }
        false
    }

    #[inline]
    fn mouse_btn_idx(btn: HookMouseButton) -> usize {
        match btn {
            HookMouseButton::Left => 0,
            HookMouseButton::Right => 1,
        }
    }

    pub fn mark_target_mouse_down(&self, btn: HookMouseButton) {
        self.mark_target_mouse_down_at(btn, monotonic_ms());
    }

    pub fn mark_target_mouse_down_at(&self, btn: HookMouseButton, now_ms: u64) {
        self.target_mouse_down_ms[Self::mouse_btn_idx(btn)]
            .store(now_ms.max(1), Ordering::Release);
    }

    pub fn take_target_mouse_down(&self, btn: HookMouseButton, max_age_ms: u64) -> bool {
        self.take_target_mouse_down_at(btn, max_age_ms, monotonic_ms())
    }

    pub fn take_target_mouse_down_at(
        &self,
        btn: HookMouseButton,
        max_age_ms: u64,
        now_ms: u64,
    ) -> bool {
        let ts =
            self.target_mouse_down_ms[Self::mouse_btn_idx(btn)].swap(0, Ordering::AcqRel);
        ts != 0 && now_ms.saturating_sub(ts) <= max_age_ms
    }

    pub fn has_recent_target_mouse_down(&self, max_age_ms: u64) -> bool {
        self.has_recent_target_mouse_down_at(max_age_ms, monotonic_ms())
    }

    pub fn has_recent_target_mouse_down_at(&self, max_age_ms: u64, now_ms: u64) -> bool {
        for slot in &self.target_mouse_down_ms {
            let ts = slot.load(Ordering::Acquire);
            if ts != 0 {
                if now_ms.saturating_sub(ts) <= max_age_ms {
                    return true;
                }
                let _ = slot.compare_exchange(ts, 0, Ordering::AcqRel, Ordering::Acquire);
            }
        }
        false
    }

    pub fn apply_config(&self, mut new_cfg: Config, persist: bool) -> Result<(), String> {
        new_cfg.validate_and_migrate()?;
        if persist {
            if let Some(path) = &self.config_path {
                new_cfg.save_atomic(path)?;
            }
        }
        let triggers = new_cfg.active_triggers_map();
        let timing = new_cfg.timing_config();
        let vid_pids = new_cfg.target_vid_pids();
        let devices = enumerate_raw_input_devices(&vid_pids);
        let mi02_present = self.is_mi02_winusb_active()
            || crate::winusb_mi02::has_target_mi02_usb_node(&vid_pids);

        self.trigger_engine.cancel_all();
        *self.config.write().unwrap() = new_cfg;
        *self.active_triggers.write().unwrap() = triggers.clone();
        self.double_press_ms
            .store(timing.double_press_ms, Ordering::Release);
        self.long_press_ms
            .store(timing.long_press_ms, Ordering::Release);
        *self.target_vid_pids.write().unwrap() = vid_pids;
        *self.devices.write().unwrap() = devices;
        self.mi02_usb_present.store(mi02_present, Ordering::Release);
        self.hook_mask
            .update_from_triggers_with_isolation(&triggers, self.is_mi02_winusb_active());
        self.device_cache_generation.fetch_add(1, Ordering::Release);
        self.notify_raw_prewarm();
        self.notify_winusb_rescan();
        self.bump_state_version();
        self.notify_hook_sync();
        self.notify_tray_refresh();
        Ok(())
    }

    pub fn refresh_devices(&self) {
        let targets = self.target_vid_pids.read().unwrap().clone();
        let list = enumerate_raw_input_devices(&targets);
        let mi02_present = self.is_mi02_winusb_active()
            || crate::winusb_mi02::has_target_mi02_usb_node(&targets);
        *self.devices.write().unwrap() = list;
        self.mi02_usb_present.store(mi02_present, Ordering::Release);
        self.device_cache_generation.fetch_add(1, Ordering::Release);
        self.notify_raw_prewarm();
        self.notify_winusb_rescan();
        self.bump_state_version();
    }

    pub fn get_button_triggers(&self, button: ButtonId) -> ButtonTriggers {
        let guard = self.active_triggers.read().unwrap();
        guard.get(&button).cloned().unwrap_or_default()
    }

    pub fn has_any_trigger(&self, button: ButtonId) -> bool {
        let guard = self.active_triggers.read().unwrap();
        guard.get(&button).map(|t| t.has_any()).unwrap_or(false)
    }

    pub fn timing_config(&self) -> TimingConfig {
        TimingConfig {
            double_press_ms: self.double_press_ms.load(Ordering::Acquire),
            long_press_ms: self.long_press_ms.load(Ordering::Acquire),
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn set_paused(&self, paused: bool) {
        let prev = self.paused.swap(paused, Ordering::AcqRel);
        self.correlator.clear_all();
        self.trigger_engine.cancel_all();
        if prev != paused {
            self.bump_state_version();
            self.notify_hook_sync();
            self.notify_tray_refresh();
        }
    }

    pub fn touch_ui_heartbeat(&self) {
        self.learn_last_heartbeat_ms
            .store(monotonic_ms(), Ordering::Release);
    }

    pub fn check_watchdogs_at(&self, now_ms: u64) {
        if self.recording_shortcut.load(Ordering::Acquire) {
            let started = self.recording_started_ms.load(Ordering::Acquire);
            if started > 0 && now_ms.saturating_sub(started) >= RECORDING_TIMEOUT_MS {
                self.set_recording(false);
            }
        }
        if self.learn_mode.load(Ordering::Acquire) {
            let hb = self.learn_last_heartbeat_ms.load(Ordering::Acquire);
            if hb > 0 && now_ms.saturating_sub(hb) >= LEARN_HEARTBEAT_TIMEOUT_MS {
                self.set_learn_mode(false);
            }
        }
    }

    pub fn check_watchdogs(&self) {
        self.check_watchdogs_at(monotonic_ms());
    }

    pub fn is_recording(&self) -> bool {
        if !self.recording_shortcut.load(Ordering::Acquire) {
            return false;
        }
        self.check_watchdogs();
        self.recording_shortcut.load(Ordering::Acquire)
    }

    pub fn set_recording(&self, recording: bool) {
        if recording {
            self.recording_started_ms
                .store(monotonic_ms(), Ordering::Release);
        } else {
            self.recording_started_ms.store(0, Ordering::Release);
        }
        let prev = self.recording_shortcut.swap(recording, Ordering::AcqRel);
        if recording || prev != recording {
            self.trigger_engine.cancel_all();
        }
        if prev != recording {
            self.bump_state_version();
            self.notify_hook_sync();
        }
    }

    pub fn is_learn_mode(&self) -> bool {
        if !self.learn_mode.load(Ordering::Acquire) {
            return false;
        }
        self.check_watchdogs();
        self.learn_mode.load(Ordering::Acquire)
    }

    pub fn set_learn_mode(&self, learn: bool) {
        if learn {
            self.touch_ui_heartbeat();
        }
        let prev = self.learn_mode.swap(learn, Ordering::AcqRel);
        if learn || prev != learn {
            self.trigger_engine.cancel_all();
        }
        if prev != learn {
            self.bump_state_version();
            self.notify_hook_sync();
        }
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
        self.events_cvar.notify_all();
    }

    pub fn wait_for_updates(
        &self,
        since_seq: u64,
        det_since: u64,
        expected_state_ver: Option<u64>,
        wait_ms: u64,
    ) -> (Vec<MonitorEventEntry>, u64, Option<String>, u64) {
        let clamped_ms = wait_ms.min(15_000);
        let mut guard = self.events.lock().unwrap();

        let has_update = |g: &EventRingBuffer| -> bool {
            g.items.iter().any(|e| e.seq > since_seq)
                || g.last_detected_seq > det_since
                || expected_state_ver
                    .map(|v| self.state_version.load(Ordering::Acquire) != v)
                    .unwrap_or(false)
                || self.shutdown.load(Ordering::Acquire)
        };

        if clamped_ms > 0 && !has_update(&guard) {
            let deadline = Instant::now() + Duration::from_millis(clamped_ms);
            loop {
                let rem = deadline.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    break;
                }
                let (next_g, wait_res) = self.events_cvar.wait_timeout(guard, rem).unwrap();
                guard = next_g;
                if has_update(&guard) || wait_res.timed_out() {
                    break;
                }
            }
        }

        let items = guard
            .items
            .iter()
            .filter(|e| e.seq > since_seq)
            .cloned()
            .collect();
        let det_seq = guard.last_detected_seq;
        let det_btn = guard.last_detected_button.clone();
        let cur_ver = self.state_version.load(Ordering::Acquire);
        (items, det_seq, det_btn, cur_ver)
    }

    pub fn clear_events(&self) {
        let mut guard = self.events.lock().unwrap();
        guard.items.clear();
        self.events_cvar.notify_all();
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
    use crate::actions::Action;
    use crate::trigger_engine::TriggerKind;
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
        assert!(!state.hook_mask.any_vk());
        assert!(!state.hook_mask.any_mouse());
    }

    #[test]
    fn active_hook_mask_any_vk_and_any_mouse() {
        let (tx, _rx) = mpsc::channel();
        let state = AppState::new(Config::default(), None, "tok".to_string(), tx);
        assert!(!state.hook_mask.any_vk());
        assert!(!state.hook_mask.any_mouse());

        let mut cfg = Config::default();
        cfg.active_profile_mut()
            .set_action(ButtonId::ConsumerMic, Action::Block)
            .unwrap();
        state.apply_config(cfg.clone(), false).unwrap();
        // BLE 마이크 VK 0xAA가 등록되므로 any_vk() 활성, any_mouse() 비활성
        assert!(state.hook_mask.any_vk());
        assert!(!state.hook_mask.any_mouse());

        cfg.active_profile_mut()
            .set_action(ButtonId::ConsumerMic, Action::Passthrough)
            .unwrap();
        cfg.active_profile_mut()
            .set_action(ButtonId::MouseLeft, Action::Block)
            .unwrap();
        state.apply_config(cfg.clone(), false).unwrap();
        assert!(!state.hook_mask.any_vk());
        assert!(state.hook_mask.any_mouse());
    }

    #[test]
    fn watchdogs_auto_expire_recording_and_learn_mode() {
        let (tx, _rx) = mpsc::channel();
        let state = AppState::new(Config::default(), None, "tok".to_string(), tx);

        state.set_recording(true);
        state.set_learn_mode(true);
        let t_rec = state.recording_started_ms.load(Ordering::Acquire);
        let t_lrn = state.learn_last_heartbeat_ms.load(Ordering::Acquire);
        assert!(state.recording_shortcut.load(Ordering::Acquire));
        assert!(state.learn_mode.load(Ordering::Acquire));

        // 24초 경과: learn_mode / recording 모두 유지
        state.check_watchdogs_at(t_lrn.max(t_rec) + 24_000);
        assert!(state.learn_mode.load(Ordering::Acquire));
        assert!(state.recording_shortcut.load(Ordering::Acquire));

        // 25초 경과: learn_mode 만료, recording 유지
        state.check_watchdogs_at(t_lrn + 25_000);
        assert!(!state.learn_mode.load(Ordering::Acquire));
        assert!(state.recording_shortcut.load(Ordering::Acquire));

        // 30초 경과: recording 만료
        state.check_watchdogs_at(t_rec + 30_000);
        assert!(!state.recording_shortcut.load(Ordering::Acquire));
    }

    #[test]
    fn last_active_mouse_is_target_updates_and_resets() {
        let (tx, _rx) = mpsc::channel();
        let state = AppState::new(Config::default(), None, "tok".to_string(), tx);

        assert!(!state.last_active_mouse_is_target());
        state.set_last_active_mouse_is_target(true);
        assert!(state.last_active_mouse_is_target());
        state.set_last_active_mouse_is_target(false);
        assert!(!state.last_active_mouse_is_target());
    }

    #[test]
    fn target_key_and_mouse_down_track_and_consume_once() {
        let (tx, _rx) = mpsc::channel();
        let state = AppState::new(Config::default(), None, "tok".to_string(), tx);

        state.mark_target_key_down_at(0x5D, 1_000);
        assert!(state.has_recent_target_key_down_at(1500, 1_400));
        assert!(state.take_target_key_down_at(0x5D, 1500, 1_400));
        assert!(!state.take_target_key_down_at(0x5D, 1500, 1_410));
        assert!(!state.has_recent_target_key_down_at(1500, 1_420));

        // 1500ms 안전 상한 만료 시 자동 정리
        state.mark_target_key_down_at(0x5D, 2_000);
        assert!(!state.has_recent_target_key_down_at(1500, 3_501));
        assert!(!state.take_target_key_down_at(0x5D, 1500, 3_501));

        state.mark_target_mouse_down_at(HookMouseButton::Right, 5_000);
        assert!(state.has_recent_target_mouse_down_at(1500, 5_300));
        assert!(state.take_target_mouse_down_at(HookMouseButton::Right, 1500, 5_300));
        assert!(!state.has_recent_target_mouse_down_at(1500, 5_310));
    }

    #[test]
    fn hook_mask_activates_when_only_double_or_long_is_set_with_passthrough_single() {
        let (tx, _rx) = mpsc::channel();
        let state = AppState::new(Config::default(), None, "tok".to_string(), tx);
        assert!(!state.hook_mask.contains_vk(0x5D));
        assert!(!state.hook_mask.contains_vk(0xA6));
        assert!(!state.hook_mask.contains_mouse(HookMouseButton::Right));

        let mut cfg = Config::default();
        // 전구/메뉴: single=Passthrough, double=Enter
        cfg.active_profile_mut()
            .set_trigger_action(
                ButtonId::KeyMenu,
                TriggerKind::Double,
                Action::Shortcut {
                    modifiers: vec![],
                    key: "Enter".to_string(),
                },
            )
            .unwrap();
        // 뒤로가기(짧게): single=Passthrough, long=Block
        cfg.active_profile_mut()
            .set_trigger_action(ButtonId::ConsumerBackShort, TriggerKind::Long, Action::Block)
            .unwrap();
        // 자이로 우클릭: single=Passthrough, double=Block
        cfg.active_profile_mut()
            .set_trigger_action(ButtonId::MouseRight, TriggerKind::Double, Action::Block)
            .unwrap();

        state.apply_config(cfg.clone(), false).unwrap();
        assert!(state.hook_mask.contains_vk(0x5D));
        assert!(state.hook_mask.contains_vk(0xA6));
        assert!(state.hook_mask.contains_mouse(HookMouseButton::Right));
        assert!(state.has_any_trigger(ButtonId::KeyMenu));

        // 다시 모두 Passthrough로 복구하면 훅 비트가 0이 됨
        cfg.active_profile_mut()
            .set_trigger_action(ButtonId::KeyMenu, TriggerKind::Double, Action::Passthrough)
            .unwrap();
        cfg.active_profile_mut()
            .set_trigger_action(
                ButtonId::ConsumerBackShort,
                TriggerKind::Long,
                Action::Passthrough,
            )
            .unwrap();
        cfg.active_profile_mut()
            .set_trigger_action(
                ButtonId::MouseRight,
                TriggerKind::Double,
                Action::Passthrough,
            )
            .unwrap();
        state.apply_config(cfg, false).unwrap();
        assert!(!state.hook_mask.any_vk());
        assert!(!state.hook_mask.any_mouse());
    }

    #[test]
    fn mi02_winusb_isolation_excludes_keyboard_vks_from_hook_mask_and_falls_back_cleanly() {
        let (tx, _rx) = mpsc::channel();
        let state = AppState::new(Config::default(), None, "tok".to_string(), tx);

        let mut cfg = Config::default();
        for (btn, trig, act) in [
            (ButtonId::KeyUp, TriggerKind::Single, Action::Block),
            (ButtonId::KeyDel, TriggerKind::Single, Action::Block),
            (
                ButtonId::KeyMenu,
                TriggerKind::Double,
                Action::Shortcut {
                    modifiers: vec![],
                    key: "Enter".to_string(),
                },
            ),
            (ButtonId::KeyPgUp, TriggerKind::Long, Action::Block),
            (ButtonId::ConsumerBackShort, TriggerKind::Single, Action::Block),
            (ButtonId::MouseRight, TriggerKind::Single, Action::Block),
        ] {
            cfg.active_profile_mut()
                .set_trigger_action(btn, trig, act)
                .unwrap();
        }
        state.apply_config(cfg, false).unwrap();

        // 무드라이버(HID 공용) 모드: MI_02 키보드 + Consumer VK + Mouse 훅 모두 활성
        assert!(!state.is_mi02_winusb_active());
        for vk in [0x26u16, 0x08, 0x2E, 0x5D, 0x21, 0xA6] {
            assert!(state.hook_mask.contains_vk(vk), "expected vk 0x{:02X} hooked", vk);
        }
        assert!(state.hook_mask.contains_mouse(HookMouseButton::Right));

        // WinUSB 격리 활성: 모든 MI_02 키보드 VK(단타/2연타/롱프레스)는 hook_mask에서 0% 제외!
        state.set_mi02_winusb_active(
            true,
            Some(r"\\?\usb#vid_1915&pid_1025&mi_02#test#{8b4c6d2e}".to_string()),
        );
        assert!(state.is_mi02_winusb_active());
        assert_eq!(state.mi02_isolation_state(), "winusb_active");
        for vk in [0x26u16, 0x28, 0x25, 0x27, 0x21, 0x22, 0x08, 0x2E, 0x5D] {
            assert!(
                !state.hook_mask.contains_vk(vk),
                "MI_02 vk 0x{:02X} must NOT be hooked when WinUSB active",
                vk
            );
        }
        // Consumer VK(0xA6)와 Mouse Right 훅은 정상 유지
        assert!(state.hook_mask.contains_vk(0xA6));
        assert!(state.hook_mask.contains_mouse(HookMouseButton::Right));

        // MI_02만 매핑되어 있고 Consumer/Mouse 매핑이 없는 프로필이면 WinUSB 활성 시 any_vk() == false
        let mut mi02_only_cfg = Config::default();
        mi02_only_cfg
            .active_profile_mut()
            .set_action(ButtonId::KeyUp, Action::Block)
            .unwrap();
        state.apply_config(mi02_only_cfg, false).unwrap();
        assert!(!state.hook_mask.any_vk());

        // WinUSB 연결 해제 시 즉시 무드라이버 모드로 자동 폴백하여 MI_02 VK 훅 복원
        state.set_mi02_winusb_active(false, None);
        assert!(!state.is_mi02_winusb_active());
        assert!(state.hook_mask.contains_vk(0x26));
        assert!(state.hook_mask.any_vk());
    }

    #[test]
    fn mi02_isolation_state_reports_expected_labels() {
        let (tx, _rx) = mpsc::channel();
        let state = AppState::new(Config::default(), None, "tok".to_string(), tx);

        state.mi02_usb_present.store(false, Ordering::Release);
        state.set_mi02_winusb_active(false, None);
        assert_eq!(state.mi02_isolation_state(), "disconnected");

        state.mi02_usb_present.store(true, Ordering::Release);
        assert_eq!(state.mi02_isolation_state(), "hid_shared");

        state.set_mi02_winusb_active(true, Some("test_path".to_string()));
        assert_eq!(state.mi02_isolation_state(), "winusb_active");

        state.set_mi02_winusb_active(false, None);
        assert_eq!(state.mi02_isolation_state(), "hid_shared");
    }
}
