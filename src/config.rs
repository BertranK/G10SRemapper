//! 설정(config.json), 프로필 관리, 기본값 마이그레이션 및 원자적 저장.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::actions::Action;
use crate::buttons::ButtonId;
use crate::device_match::VidPid;
use crate::json::{parse_json, to_json_pretty, JsonValue};
use crate::trigger_engine::{ButtonTriggers, TimingConfig, TriggerKind};

pub const CURRENT_CONFIG_VERSION: u32 = 1;
pub const DEFAULT_LANGUAGE: &str = crate::i18n::DEFAULT_LANGUAGE;
pub const DEFAULT_PROFILE_NAME: &str = "Default";
pub const DEFAULT_DEVICE_LABEL: &str = "G10S Pro BT (2.4G Adapter)";
pub const DEFAULT_DOUBLE_PRESS_MS: u32 = 280;
pub const MIN_DOUBLE_PRESS_MS: u32 = 150;
pub const MAX_DOUBLE_PRESS_MS: u32 = 600;
pub const DEFAULT_LONG_PRESS_MS: u32 = 450;
pub const MIN_LONG_PRESS_MS: u32 = 250;
pub const MAX_LONG_PRESS_MS: u32 = 1500;

#[allow(dead_code)]
pub fn normalize_language(raw: &str) -> Result<String, String> {
    crate::i18n::normalize_language(raw)
}

pub fn localized_device_label_for_lang(label: &str, lang: &str) -> String {
    let trimmed = label.trim();
    if trimmed == "사용자 지정 장치" || trimmed == "Custom Device" {
        return crate::i18n::tr(lang, "defaultCustomLabel").to_string();
    }
    let adapter_lbl = crate::i18n::tr(lang, "adapter24gLabel");
    label
        .replace("2.4G 어댑터", adapter_lbl)
        .replace("2.4G Adapter", adapter_lbl)
        .replace("2.4G adapter", adapter_lbl)
}

// Rust-side mirror of UI's localizeDeviceLabel; exercised directly by unit tests.
#[allow(dead_code)]
pub fn localized_device_label(label: &str, is_english: bool) -> String {
    localized_device_label_for_lang(label, if is_english { "en" } else { "ko" })
}

pub fn localized_profile_name_for_lang<'a>(name: &'a str, lang: &str) -> &'a str {
    if name == DEFAULT_PROFILE_NAME || name == "기본" {
        crate::i18n::tr(lang, "defaultProfileName")
    } else {
        name
    }
}

#[allow(dead_code)]
pub fn localized_profile_name<'a>(name: &'a str, is_english: bool) -> &'a str {
    localized_profile_name_for_lang(name, if is_english { "en" } else { "ko" })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetDeviceEntry {
    pub vid_pid: VidPid,
    pub label: String,
}

impl TargetDeviceEntry {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("vid_pid", JsonValue::String(self.vid_pid.format_colon())),
            ("label", JsonValue::String(self.label.clone())),
        ])
    }

    pub fn from_json(v: &JsonValue) -> Result<Self, String> {
        let vp_str = v
            .get("vid_pid")
            .and_then(|x| x.as_str())
            .ok_or_else(|| "target_devices entry missing 'vid_pid'".to_string())?;
        let vid_pid = VidPid::parse_hex_pair(vp_str)?;
        let label = v
            .get("label")
            .and_then(|x| x.as_str())
            .unwrap_or("Custom Device")
            .trim()
            .to_string();
        let label = if label.is_empty() {
            vid_pid.format_usb()
        } else {
            label
        };
        Ok(TargetDeviceEntry { vid_pid, label })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub mappings: BTreeMap<String, Action>,
    pub double_press_mappings: BTreeMap<String, Action>,
    pub long_press_mappings: BTreeMap<String, Action>,
}

fn action_map_to_json(map: &BTreeMap<String, Action>) -> JsonValue {
    let mut pairs = Vec::new();
    for (k, act) in map {
        if !act.is_passthrough() {
            pairs.push((k.clone(), act.to_json()));
        }
    }
    JsonValue::Object(pairs)
}

fn parse_action_map(v: &JsonValue, field: &str) -> Result<BTreeMap<String, Action>, String> {
    let mut map = BTreeMap::new();
    match v.get(field) {
        None | Some(JsonValue::Null) => Ok(map),
        Some(val) => {
            let m_obj = val
                .as_object()
                .ok_or_else(|| format!("'{}' field must be a JSON object", field))?;
            for (k, av) in m_obj {
                if ButtonId::from_key(k).is_none() {
                    return Err(format!("Unknown button key: '{}'", k));
                }
                let act = Action::from_json(av)?;
                if !act.is_passthrough() {
                    map.insert(k.clone(), act);
                }
            }
            Ok(map)
        }
    }
}

fn validate_action_map(map: &mut BTreeMap<String, Action>) -> Result<(), String> {
    let keys: Vec<String> = map.keys().cloned().collect();
    for k in keys {
        if ButtonId::from_key(&k).is_none() {
            return Err(format!("Unknown button key: '{}'", k));
        }
    }
    map.retain(|_, act| !act.is_passthrough());
    for act in map.values() {
        act.validate()?;
    }
    Ok(())
}

impl Profile {
    pub fn empty_default(name: &str) -> Self {
        Profile {
            name: name.to_string(),
            mappings: BTreeMap::new(),
            double_press_mappings: BTreeMap::new(),
            long_press_mappings: BTreeMap::new(),
        }
    }

    #[cfg(test)]
    fn map_ref(&self, trigger: TriggerKind) -> &BTreeMap<String, Action> {
        match trigger {
            TriggerKind::Single => &self.mappings,
            TriggerKind::Double => &self.double_press_mappings,
            TriggerKind::Long => &self.long_press_mappings,
        }
    }

    fn map_mut(&mut self, trigger: TriggerKind) -> &mut BTreeMap<String, Action> {
        match trigger {
            TriggerKind::Single => &mut self.mappings,
            TriggerKind::Double => &mut self.double_press_mappings,
            TriggerKind::Long => &mut self.long_press_mappings,
        }
    }

    #[cfg(test)]
    pub fn get_trigger_action(&self, button: ButtonId, trigger: TriggerKind) -> &Action {
        self.map_ref(trigger)
            .get(button.key())
            .unwrap_or(&Action::Passthrough)
    }

    #[cfg(test)]
    pub fn get_action(&self, button: ButtonId) -> &Action {
        self.get_trigger_action(button, TriggerKind::Single)
    }

    pub fn set_trigger_action(
        &mut self,
        button: ButtonId,
        trigger: TriggerKind,
        action: Action,
    ) -> Result<(), String> {
        action.validate()?;
        let map = self.map_mut(trigger);
        if action.is_passthrough() {
            map.remove(button.key());
        } else {
            map.insert(button.key().to_string(), action);
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn set_action(&mut self, button: ButtonId, action: Action) -> Result<(), String> {
        self.set_trigger_action(button, TriggerKind::Single, action)
    }

    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("name", JsonValue::String(self.name.clone())),
            ("mappings", action_map_to_json(&self.mappings)),
            (
                "double_press_mappings",
                action_map_to_json(&self.double_press_mappings),
            ),
            (
                "long_press_mappings",
                action_map_to_json(&self.long_press_mappings),
            ),
        ])
    }

    pub fn from_json(v: &JsonValue) -> Result<Self, String> {
        let name = v
            .get("name")
            .and_then(|x| x.as_str())
            .ok_or_else(|| "Profile is missing 'name'".to_string())?
            .trim()
            .to_string();
        if name.is_empty() {
            return Err("Profile name cannot be empty".to_string());
        }
        let mappings = parse_action_map(v, "mappings")?;
        let double_press_mappings = parse_action_map(v, "double_press_mappings")?;
        let long_press_mappings = parse_action_map(v, "long_press_mappings")?;
        Ok(Profile {
            name,
            mappings,
            double_press_mappings,
            long_press_mappings,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub version: u32,
    pub language: String,
    pub advanced_mode: bool,
    pub active_profile: String,
    pub double_press_ms: u32,
    pub long_press_ms: u32,
    pub target_devices: Vec<TargetDeviceEntry>,
    pub profiles: Vec<Profile>,
}

impl Default for Config {
    /// 초기/기본 상태는 어떤 프리셋 매핑도 걸지 않고 100% 원본 유지(Passthrough)한다.
    fn default() -> Self {
        Config {
            version: CURRENT_CONFIG_VERSION,
            language: DEFAULT_LANGUAGE.to_string(),
            advanced_mode: false,
            active_profile: DEFAULT_PROFILE_NAME.to_string(),
            double_press_ms: DEFAULT_DOUBLE_PRESS_MS,
            long_press_ms: DEFAULT_LONG_PRESS_MS,
            target_devices: vec![TargetDeviceEntry {
                vid_pid: VidPid::DEFAULT_G10S,
                label: DEFAULT_DEVICE_LABEL.to_string(),
            }],
            profiles: vec![Profile::empty_default(DEFAULT_PROFILE_NAME)],
        }
    }
}

fn parse_timing_ms(v: &JsonValue, field: &str, default_val: u32) -> Result<u32, String> {
    match v.get(field) {
        None | Some(JsonValue::Null) => Ok(default_val),
        Some(val) => {
            let n = val
                .as_u64()
                .ok_or_else(|| format!("'{}' field must be a non-negative integer", field))?;
            u32::try_from(n)
                .map_err(|_| format!("'{}' value exceeds allowed range: {}", field, n))
        }
    }
}

impl Config {
    #[allow(dead_code)]
    pub fn is_english(&self) -> bool {
        self.language == "en"
    }

    pub fn validate_and_migrate(&mut self) -> Result<(), String> {
        if self.version == 0 {
            self.version = CURRENT_CONFIG_VERSION;
        }
        self.language = crate::i18n::normalize_language_or_default(&self.language);
        if !(MIN_DOUBLE_PRESS_MS..=MAX_DOUBLE_PRESS_MS).contains(&self.double_press_ms) {
            return Err(format!(
                "double_press_ms ({}) must be between {} and {} ms",
                self.double_press_ms, MIN_DOUBLE_PRESS_MS, MAX_DOUBLE_PRESS_MS
            ));
        }
        if !(MIN_LONG_PRESS_MS..=MAX_LONG_PRESS_MS).contains(&self.long_press_ms) {
            return Err(format!(
                "long_press_ms ({}) must be between {} and {} ms",
                self.long_press_ms, MIN_LONG_PRESS_MS, MAX_LONG_PRESS_MS
            ));
        }
        if self.target_devices.is_empty() {
            self.target_devices.push(TargetDeviceEntry {
                vid_pid: VidPid::DEFAULT_G10S,
                label: DEFAULT_DEVICE_LABEL.to_string(),
            });
        } else {
            // 중복 VID/PID 제거
            let mut deduped = Vec::new();
            for entry in self.target_devices.drain(..) {
                if !deduped
                    .iter()
                    .any(|e: &TargetDeviceEntry| e.vid_pid == entry.vid_pid)
                {
                    deduped.push(entry);
                }
            }
            self.target_devices = deduped;
        }

        if self.profiles.is_empty() {
            self.profiles
                .push(Profile::empty_default(DEFAULT_PROFILE_NAME));
        }

        // 프로필 이름 중복 검사 및 매핑 유효성 검사
        let mut seen_names = std::collections::HashSet::new();
        for p in &mut self.profiles {
            let trimmed = p.name.trim().to_string();
            if trimmed.is_empty() {
                return Err("Profile name cannot be empty".to_string());
            }
            p.name = trimmed;
            if !seen_names.insert(p.name.clone()) {
                return Err(format!("Duplicate profile name: '{}'", p.name));
            }
            validate_action_map(&mut p.mappings)?;
            validate_action_map(&mut p.double_press_mappings)?;
            validate_action_map(&mut p.long_press_mappings)?;
        }

        if !self.profiles.iter().any(|p| p.name == self.active_profile) {
            self.active_profile = self.profiles[0].name.clone();
        }
        Ok(())
    }

    pub fn active_profile_ref(&self) -> &Profile {
        self.profiles
            .iter()
            .find(|p| p.name == self.active_profile)
            .unwrap_or(&self.profiles[0])
    }

    pub fn active_profile_mut(&mut self) -> &mut Profile {
        let name = self.active_profile.clone();
        if let Some(idx) = self.profiles.iter().position(|p| p.name == name) {
            &mut self.profiles[idx]
        } else {
            &mut self.profiles[0]
        }
    }

    pub fn active_mappings_map(&self) -> BTreeMap<ButtonId, Action> {
        let mut map = BTreeMap::new();
        for (k, act) in &self.active_profile_ref().mappings {
            if !act.is_passthrough() {
                if let Some(btn) = ButtonId::from_key(k) {
                    map.insert(btn, act.clone());
                }
            }
        }
        map
    }

    pub fn active_triggers_map(&self) -> BTreeMap<ButtonId, ButtonTriggers> {
        let prof = self.active_profile_ref();
        let mut map: BTreeMap<ButtonId, ButtonTriggers> = BTreeMap::new();
        for (k, act) in &prof.mappings {
            if !act.is_passthrough() {
                if let Some(btn) = ButtonId::from_key(k) {
                    map.entry(btn).or_default().single = Some(act.clone());
                }
            }
        }
        for (k, act) in &prof.double_press_mappings {
            if !act.is_passthrough() {
                if let Some(btn) = ButtonId::from_key(k) {
                    map.entry(btn).or_default().double = Some(act.clone());
                }
            }
        }
        for (k, act) in &prof.long_press_mappings {
            if !act.is_passthrough() {
                if let Some(btn) = ButtonId::from_key(k) {
                    map.entry(btn).or_default().long = Some(act.clone());
                }
            }
        }
        map
    }

    pub fn timing_config(&self) -> TimingConfig {
        TimingConfig {
            double_press_ms: self.double_press_ms,
            long_press_ms: self.long_press_ms,
        }
    }

    pub fn target_vid_pids(&self) -> Vec<VidPid> {
        self.target_devices.iter().map(|d| d.vid_pid).collect()
    }

    pub fn switch_profile(&mut self, name: &str) -> Result<(), String> {
        if self.profiles.iter().any(|p| p.name == name) {
            self.active_profile = name.to_string();
            Ok(())
        } else {
            Err(format!("Profile does not exist: '{}'", name))
        }
    }

    pub fn clone_profile(
        &mut self,
        source_name: Option<&str>,
        new_name: &str,
        activate: bool,
    ) -> Result<(), String> {
        let target = new_name.trim();
        if target.is_empty() {
            return Err("Please enter a profile name".to_string());
        }
        if self.profiles.iter().any(|p| p.name == target) {
            return Err(format!("Profile name already exists: '{}'", target));
        }
        let new_profile = match source_name {
            None => Profile::empty_default(target),
            Some(src_name) => {
                let src = self
                    .profiles
                    .iter()
                    .find(|p| p.name == src_name)
                    .ok_or_else(|| format!("Source profile does not exist: '{}'", src_name))?;
                Profile {
                    name: target.to_string(),
                    mappings: src.mappings.clone(),
                    double_press_mappings: src.double_press_mappings.clone(),
                    long_press_mappings: src.long_press_mappings.clone(),
                }
            }
        };
        self.profiles.push(new_profile);
        if activate {
            self.active_profile = target.to_string();
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn add_profile(&mut self, name: &str) -> Result<(), String> {
        let t = name.trim();
        if t.is_empty() {
            return Err("Please enter a profile name".to_string());
        }
        if self.profiles.iter().any(|p| p.name == t) {
            return Err(format!("Profile name already exists: '{}'", t));
        }
        self.profiles.push(Profile::empty_default(t));
        self.active_profile = t.to_string();
        Ok(())
    }

    #[cfg(test)]
    pub fn rename_profile(&mut self, old_name: &str, new_name: &str) -> Result<(), String> {
        let t = new_name.trim();
        if t.is_empty() {
            return Err("Please enter a new profile name".to_string());
        }
        if old_name != t && self.profiles.iter().any(|p| p.name == t) {
            return Err(format!("Profile name already exists: '{}'", t));
        }
        let idx = self
            .profiles
            .iter()
            .position(|p| p.name == old_name)
            .ok_or_else(|| format!("Profile does not exist: '{}'", old_name))?;
        self.profiles[idx].name = t.to_string();
        if self.active_profile == old_name {
            self.active_profile = t.to_string();
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn duplicate_profile(&mut self, source_name: &str, new_name: &str) -> Result<(), String> {
        self.clone_profile(Some(source_name), new_name, true)
    }

    #[cfg(test)]
    pub fn delete_profile(&mut self, name: &str) -> Result<(), String> {
        if self.profiles.len() <= 1 {
            return Err("At least one profile must remain".to_string());
        }
        let idx = self
            .profiles
            .iter()
            .position(|p| p.name == name)
            .ok_or_else(|| format!("Profile does not exist: '{}'", name))?;
        self.profiles.remove(idx);
        if self.active_profile == name {
            self.active_profile = self.profiles[0].name.clone();
        }
        Ok(())
    }

    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("version", JsonValue::Number(self.version as f64)),
            ("language", JsonValue::String(self.language.clone())),
            ("advanced_mode", JsonValue::Bool(self.advanced_mode)),
            (
                "active_profile",
                JsonValue::String(self.active_profile.clone()),
            ),
            (
                "double_press_ms",
                JsonValue::Number(self.double_press_ms as f64),
            ),
            ("long_press_ms", JsonValue::Number(self.long_press_ms as f64)),
            (
                "target_devices",
                JsonValue::Array(self.target_devices.iter().map(|d| d.to_json()).collect()),
            ),
            (
                "profiles",
                JsonValue::Array(self.profiles.iter().map(|p| p.to_json()).collect()),
            ),
        ])
    }

    pub fn to_json_pretty(&self) -> String {
        to_json_pretty(&self.to_json())
    }

    pub fn from_json_str(s: &str) -> Result<Self, String> {
        let val = parse_json(s)?;
        Self::from_json(&val)
    }

    pub fn from_json(v: &JsonValue) -> Result<Self, String> {
        let version = v
            .get("version")
            .and_then(|x| x.as_u64())
            .map(|n| n as u32)
            .unwrap_or(0);

        let language = match v.get("language").and_then(|x| x.as_str()) {
            Some(s) => crate::i18n::normalize_language_or_default(s),
            None => DEFAULT_LANGUAGE.to_string(),
        };

        let advanced_mode = match v.get("advanced_mode") {
            None | Some(JsonValue::Null) => false,
            Some(val) => val.as_bool().ok_or_else(|| {
                "'advanced_mode' field must be a boolean (true/false)".to_string()
            })?,
        };

        let active_profile = v
            .get("active_profile")
            .and_then(|x| x.as_str())
            .unwrap_or(DEFAULT_PROFILE_NAME)
            .trim()
            .to_string();

        let double_press_ms =
            parse_timing_ms(v, "double_press_ms", DEFAULT_DOUBLE_PRESS_MS)?;
        let long_press_ms = parse_timing_ms(v, "long_press_ms", DEFAULT_LONG_PRESS_MS)?;

        let mut target_devices = Vec::new();
        if let Some(arr) = v.get("target_devices").and_then(|x| x.as_array()) {
            for item in arr {
                target_devices.push(TargetDeviceEntry::from_json(item)?);
            }
        }

        let mut profiles = Vec::new();
        if let Some(arr) = v.get("profiles").and_then(|x| x.as_array()) {
            for item in arr {
                profiles.push(Profile::from_json(item)?);
            }
        }

        let mut cfg = Config {
            version,
            language,
            advanced_mode,
            active_profile,
            double_press_ms,
            long_press_ms,
            target_devices,
            profiles,
        };
        cfg.validate_and_migrate()?;
        Ok(cfg)
    }

    pub fn load_or_default(path: &Path) -> Result<(Self, Option<String>), String> {
        if !path.exists() {
            return Ok((Config::default(), None));
        }
        let text = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read config file ({}): {}", path.display(), e))?;
        match Config::from_json_str(&text) {
            Ok(cfg) => Ok((cfg, None)),
            Err(e) => {
                // 손상된 설정은 백업 후 기본 설정으로 복구
                let backup = path.with_extension("json.bak");
                let _ = fs::copy(path, &backup);
                Ok((
                    Config::default(),
                    Some(format!(
                        "Restored default config due to syntax/schema error (backup saved to {}): {}",
                        backup.display(),
                        e
                    )),
                ))
            }
        }
    }

    pub fn save_atomic(&self, path: &Path) -> Result<(), String> {
        use std::io::Write;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config directory: {}", e))?;
        }
        let tmp = path.with_extension("json.tmp");
        let body = self.to_json_pretty();
        {
            let mut f = fs::File::create(&tmp)
                .map_err(|e| format!("Failed to create temp config file: {}", e))?;
            f.write_all(body.as_bytes())
                .map_err(|e| format!("Failed to write temp config file: {}", e))?;
            let _ = f.sync_all();
        }
        if let Err(e) = crate::win32::atomic_replace_file(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_keeps_every_button_passthrough() {
        let cfg = Config::default();
        assert_eq!(cfg.language, "en");
        assert!(cfg.is_english());
        assert!(!cfg.advanced_mode);
        assert_eq!(cfg.active_profile, "Default");
        assert_eq!(cfg.target_vid_pids(), vec![VidPid::DEFAULT_G10S]);
        assert_eq!(cfg.target_devices[0].label, "G10S Pro BT (2.4G Adapter)");
        assert!(cfg.active_mappings_map().is_empty());
        for meta in crate::buttons::ALL_BUTTONS {
            assert_eq!(cfg.active_profile_ref().get_action(meta.id), &Action::Passthrough);
        }
    }

    #[test]
    fn json_roundtrip_and_migration() {
        // 구버전(version 없음, target_devices 없음) 마이그레이션
        let old_json = r#"{
            "active_profile": "영상",
            "profiles": [
                {
                    "name": "영상",
                    "mappings": {
                        "consumer_mic": { "type": "shortcut", "modifiers": ["ctrl", "shift"], "key": "m" },
                        "key_up": { "type": "passthrough" }
                    }
                }
            ]
        }"#;
        let cfg = Config::from_json_str(old_json).unwrap();
        assert_eq!(cfg.version, CURRENT_CONFIG_VERSION);
        assert_eq!(cfg.target_vid_pids(), vec![VidPid::DEFAULT_G10S]);
        assert_eq!(cfg.active_mappings_map().len(), 1);
        assert!(cfg.active_mappings_map().contains_key(&ButtonId::ConsumerMic));

        let serialized = cfg.to_json_pretty();
        let reloaded = Config::from_json_str(&serialized).unwrap();
        assert_eq!(reloaded, cfg);
    }

    #[test]
    fn profile_crud_and_passthrough_revert() {
        let mut cfg = Config::default();
        cfg.add_profile("브라우저").unwrap();
        cfg.active_profile_mut()
            .set_action(ButtonId::KeyDel, Action::Block)
            .unwrap();
        assert_eq!(cfg.active_mappings_map().len(), 1);

        // 원본 유지로 복구 시 매핑 맵에서 즉시 제거
        cfg.active_profile_mut()
            .set_action(ButtonId::KeyDel, Action::Passthrough)
            .unwrap();
        assert!(cfg.active_mappings_map().is_empty());

        cfg.duplicate_profile("브라우저", "브라우저2").unwrap();
        cfg.rename_profile("브라우저2", "OTT").unwrap();
        assert_eq!(cfg.active_profile, "OTT");
        cfg.delete_profile("OTT").unwrap();
        assert_eq!(cfg.profiles.len(), 2);
    }

    #[test]
    fn save_atomic_replaces_existing_file_cleanly() {
        let mut dir = std::env::temp_dir();
        dir.push(format!("g10s_cfg_test_{}", std::process::id()));
        let cfg_path = dir.join("config.json");
        let tmp_path = cfg_path.with_extension("json.tmp");

        let mut cfg1 = Config::default();
        cfg1.save_atomic(&cfg_path).unwrap();
        assert!(cfg_path.exists());
        assert!(!tmp_path.exists());

        cfg1.add_profile("작업").unwrap();
        cfg1.active_profile_mut()
            .set_action(ButtonId::ConsumerMic, Action::Block)
            .unwrap();
        cfg1.save_atomic(&cfg_path).unwrap();
        assert!(!tmp_path.exists());

        let (loaded, warn) = Config::load_or_default(&cfg_path).unwrap();
        assert!(warn.is_none());
        assert_eq!(loaded, cfg1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn language_json_roundtrip_ko_and_en() {
        let mut cfg = Config::default();
        assert_eq!(cfg.language, "en");
        assert!(cfg.is_english());
        assert!(cfg.active_mappings_map().is_empty());

        cfg.language = "ko".to_string();
        assert!(!cfg.is_english());
        let ko_json = cfg.to_json_pretty();
        let ko_loaded = Config::from_json_str(&ko_json).unwrap();
        assert_eq!(ko_loaded.language, "ko");
        assert!(ko_loaded.active_mappings_map().is_empty());

        // 매핑이 있는 상태에서 언어 전환 시 매핑이 그대로 보존되어야 함
        let mut mapped = Config::default();
        mapped
            .active_profile_mut()
            .set_action(
                ButtonId::ConsumerMic,
                Action::Shortcut {
                    modifiers: vec![crate::actions::Modifier::Ctrl, crate::actions::Modifier::Shift],
                    key: "M".to_string(),
                },
            )
            .unwrap();
        mapped.language = "ko".to_string();
        let mapped_ko = Config::from_json_str(&mapped.to_json_pretty()).unwrap();
        assert_eq!(mapped_ko.language, "ko");
        assert_eq!(mapped_ko.active_mappings_map().len(), 1);
        assert_eq!(
            mapped_ko.active_profile_ref().get_action(ButtonId::ConsumerMic),
            mapped.active_profile_ref().get_action(ButtonId::ConsumerMic)
        );

        let mut back_to_en = mapped_ko;
        back_to_en.language = "en".to_string();
        let mapped_en = Config::from_json_str(&back_to_en.to_json_pretty()).unwrap();
        assert_eq!(mapped_en.language, "en");
        assert_eq!(mapped_en.active_mappings_map(), mapped.active_mappings_map());
    }

    #[test]
    fn language_omitted_empty_or_unknown_defaults_to_en() {
        for raw_json in [
            r#"{"version":1,"active_profile":"Default","profiles":[{"name":"Default","mappings":{"consumer_mic":{"type":"block"}}}]}"#,
            r#"{"version":1,"language":null,"active_profile":"Default","profiles":[{"name":"Default","mappings":{"consumer_mic":{"type":"block"}}}]}"#,
            r#"{"version":1,"language":"","active_profile":"Default","profiles":[{"name":"Default","mappings":{"consumer_mic":{"type":"block"}}}]}"#,
            r#"{"version":1,"language":"   ","active_profile":"Default","profiles":[{"name":"Default","mappings":{"consumer_mic":{"type":"block"}}}]}"#,
            r#"{"version":1,"language":"jp","active_profile":"Default","profiles":[{"name":"Default","mappings":{"consumer_mic":{"type":"block"}}}]}"#,
            r#"{"version":1,"language":"unknown_xx","active_profile":"Default","profiles":[{"name":"Default","mappings":{"consumer_mic":{"type":"block"}}}]}"#,
            r#"{"version":1,"language":123,"active_profile":"Default","profiles":[{"name":"Default","mappings":{"consumer_mic":{"type":"block"}}}]}"#,
        ] {
            let cfg = Config::from_json_str(raw_json).unwrap();
            assert_eq!(cfg.language, "en", "expected 'en' default for {}", raw_json);
            assert_eq!(cfg.active_mappings_map().len(), 1);
        }
    }

    #[test]
    fn explicit_ko_and_legacy_korean_config_preserved_untouched() {
        let legacy_ko = r#"{
            "version": 1,
            "language": "ko",
            "active_profile": "기본",
            "target_devices": [
                { "vid_pid": "1915:1025", "label": "G10S Pro BT (2.4G 어댑터)" }
            ],
            "profiles": [
                {
                    "name": "기본",
                    "mappings": {
                        "consumer_mic": { "type": "shortcut", "modifiers": ["ctrl", "shift"], "key": "M" }
                    }
                }
            ]
        }"#;
        let cfg = Config::from_json_str(legacy_ko).unwrap();
        assert_eq!(cfg.language, "ko");
        assert!(!cfg.is_english());
        assert_eq!(cfg.active_profile, "기본");
        assert_eq!(cfg.target_devices[0].label, "G10S Pro BT (2.4G 어댑터)");
        assert_eq!(cfg.active_mappings_map().len(), 1);
    }

    #[test]
    fn language_validation_normalizes_case_and_rejects_invalid() {
        let upper_en = r#"{
            "version": 1,
            "language": " EN ",
            "active_profile": "Default",
            "profiles": [{ "name": "Default", "mappings": {} }]
        }"#;
        assert_eq!(Config::from_json_str(upper_en).unwrap().language, "en");

        let upper_ko = r#"{
            "version": 1,
            "language": "KO",
            "active_profile": "기본",
            "profiles": [{ "name": "기본", "mappings": {} }]
        }"#;
        assert_eq!(Config::from_json_str(upper_ko).unwrap().language, "ko");

        for bad in ["", "   ", "jp", "invalid"] {
            assert!(normalize_language(bad).is_err(), "expected err for {}", bad);
        }
    }

    #[test]
    fn localized_labels_and_profile_names_respect_language_without_mutating_config() {
        assert_eq!(
            localized_device_label("G10S Pro BT (2.4G 어댑터)", true),
            "G10S Pro BT (2.4G Adapter)"
        );
        assert_eq!(
            localized_device_label("G10S Pro BT (2.4G Adapter)", false),
            "G10S Pro BT (2.4G 어댑터)"
        );
        assert_eq!(localized_device_label("사용자 지정 장치", true), "Custom Device");
        assert_eq!(localized_device_label("Custom Device", false), "사용자 지정 장치");
        assert_eq!(localized_device_label("My Remote", true), "My Remote");

        assert_eq!(localized_profile_name("Default", true), "Default");
        assert_eq!(localized_profile_name("Default", false), "기본");
        assert_eq!(localized_profile_name("기본", true), "Default");
        assert_eq!(localized_profile_name("기본", false), "기본");
        assert_eq!(localized_profile_name("Media", true), "Media");

        let mut cfg = Config::default();
        assert_eq!(cfg.active_profile, "Default");
        assert_eq!(cfg.target_devices[0].label, "G10S Pro BT (2.4G Adapter)");
        cfg.language = "ko".to_string();
        assert_eq!(cfg.active_profile, "Default");
        assert!(cfg.active_mappings_map().is_empty());
        assert_eq!(cfg.target_devices[0].label, "G10S Pro BT (2.4G Adapter)");
    }

    #[test]
    fn multi_trigger_schema_backward_compat_and_roundtrip() {
        // 구버전 JSON(더블/롱프레스 및 타이밍 필드 없음)도 오류 없이 기본값으로 로드
        let legacy_json = r#"{
            "version": 1,
            "active_profile": "기본",
            "profiles": [{
                "name": "기본",
                "mappings": {
                    "key_menu": { "type": "shortcut", "modifiers": ["ctrl"], "key": "E" }
                }
            }]
        }"#;
        let legacy = Config::from_json_str(legacy_json).unwrap();
        assert_eq!(legacy.double_press_ms, DEFAULT_DOUBLE_PRESS_MS);
        assert_eq!(legacy.long_press_ms, DEFAULT_LONG_PRESS_MS);
        assert!(legacy.active_profile_ref().double_press_mappings.is_empty());
        assert!(legacy.active_profile_ref().long_press_mappings.is_empty());

        // 전구/메뉴: 1회=Ctrl+E, 2연타=Enter + OK(자이로 OFF): 1회=Passthrough, 길게=Block
        let mut cfg = Config::default();
        cfg.double_press_ms = 320;
        cfg.long_press_ms = 600;
        cfg.active_profile_mut()
            .set_trigger_action(
                ButtonId::KeyMenu,
                TriggerKind::Single,
                Action::Shortcut {
                    modifiers: vec![crate::actions::Modifier::Ctrl],
                    key: "E".to_string(),
                },
            )
            .unwrap();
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
        cfg.active_profile_mut()
            .set_trigger_action(ButtonId::ConsumerOk, TriggerKind::Long, Action::Block)
            .unwrap();
        // Passthrough 저장 시 맵에 남지 않음
        cfg.active_profile_mut()
            .set_trigger_action(ButtonId::ConsumerOk, TriggerKind::Double, Action::Passthrough)
            .unwrap();

        let triggers = cfg.active_triggers_map();
        assert_eq!(triggers.len(), 2);
        let menu_tr = &triggers[&ButtonId::KeyMenu];
        assert!(menu_tr.single.is_some());
        assert!(menu_tr.double.is_some());
        assert!(menu_tr.long.is_none());
        let ok_tr = &triggers[&ButtonId::ConsumerOk];
        assert!(ok_tr.single.is_none());
        assert!(ok_tr.double.is_none());
        assert_eq!(ok_tr.long, Some(Action::Block));

        // 프로필 복제 시 3개 트리거 맵 모두 보존
        cfg.duplicate_profile("Default", "Cloned").unwrap();
        assert_eq!(
            cfg.active_profile_ref()
                .get_trigger_action(ButtonId::KeyMenu, TriggerKind::Double),
            &Action::Shortcut {
                modifiers: vec![],
                key: "Enter".to_string(),
            }
        );
        assert_eq!(
            cfg.active_profile_ref()
                .get_trigger_action(ButtonId::ConsumerOk, TriggerKind::Long),
            &Action::Block
        );

        let roundtrip = Config::from_json_str(&cfg.to_json_pretty()).unwrap();
        assert_eq!(roundtrip, cfg);
    }

    #[test]
    fn timing_validation_enforces_bounds_and_integer_types() {
        // 경계값 허용 (150, 600 / 250, 1500)
        let min_ok = r#"{"version":1,"double_press_ms":150,"long_press_ms":250,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#;
        let max_ok = r#"{"version":1,"double_press_ms":600,"long_press_ms":1500,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#;
        assert_eq!(Config::from_json_str(min_ok).unwrap().double_press_ms, 150);
        assert_eq!(Config::from_json_str(max_ok).unwrap().long_press_ms, 1500);

        // 범위 이탈 및 잘못된 타입 거부
        for bad in [
            r#"{"version":1,"double_press_ms":149,"long_press_ms":450,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
            r#"{"version":1,"double_press_ms":601,"long_press_ms":450,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
            r#"{"version":1,"double_press_ms":280,"long_press_ms":249,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
            r#"{"version":1,"double_press_ms":280,"long_press_ms":1501,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
            r#"{"version":1,"double_press_ms":"280","long_press_ms":450,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
            r#"{"version":1,"double_press_ms":280,"long_press_ms":true,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
            r#"{"version":1,"double_press_ms":-10,"long_press_ms":450,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
        ] {
            assert!(Config::from_json_str(bad).is_err(), "expected error for {}", bad);
        }
    }

    #[test]
    fn clone_profile_deep_copies_all_three_triggers_and_isolates_mutations() {
        let mut cfg = Config::default();
        cfg.add_profile("원본프로필").unwrap();
        {
            let orig = cfg.active_profile_mut();
            orig.set_trigger_action(
                ButtonId::KeyMenu,
                TriggerKind::Single,
                Action::Shortcut {
                    modifiers: vec![crate::actions::Modifier::Ctrl],
                    key: "E".to_string(),
                },
            )
            .unwrap();
            orig.set_trigger_action(
                ButtonId::KeyMenu,
                TriggerKind::Double,
                Action::Shortcut {
                    modifiers: vec![],
                    key: "Enter".to_string(),
                },
            )
            .unwrap();
            orig.set_trigger_action(
                ButtonId::ConsumerOk,
                TriggerKind::Long,
                Action::Launch {
                    program: "notepad.exe".to_string(),
                    args: "--new".to_string(),
                },
            )
            .unwrap();
        }

        cfg.clone_profile(Some("원본프로필"), " 복사본 ", true).unwrap();
        assert_eq!(cfg.active_profile, "복사본");
        assert_eq!(cfg.profiles.len(), 3);

        let orig_ref = cfg.profiles.iter().find(|p| p.name == "원본프로필").unwrap();
        let copy_ref = cfg.profiles.iter().find(|p| p.name == "복사본").unwrap();
        assert_eq!(copy_ref.mappings, orig_ref.mappings);
        assert_eq!(copy_ref.double_press_mappings, orig_ref.double_press_mappings);
        assert_eq!(copy_ref.long_press_mappings, orig_ref.long_press_mappings);

        // 복사본 수정/제거가 원본에 영향을 주지 않아야 함
        cfg.active_profile_mut()
            .set_trigger_action(ButtonId::KeyMenu, TriggerKind::Single, Action::Passthrough)
            .unwrap();
        cfg.active_profile_mut()
            .set_trigger_action(ButtonId::KeyMenu, TriggerKind::Double, Action::Block)
            .unwrap();
        cfg.active_profile_mut()
            .set_trigger_action(
                ButtonId::ConsumerMic,
                TriggerKind::Long,
                Action::Media {
                    action: crate::actions::MediaAction::Mute,
                },
            )
            .unwrap();

        let orig_after_copy_edit = cfg.profiles.iter().find(|p| p.name == "원본프로필").unwrap();
        assert_eq!(
            orig_after_copy_edit.get_trigger_action(ButtonId::KeyMenu, TriggerKind::Single),
            &Action::Shortcut {
                modifiers: vec![crate::actions::Modifier::Ctrl],
                key: "E".to_string(),
            }
        );
        assert_eq!(
            orig_after_copy_edit.get_trigger_action(ButtonId::KeyMenu, TriggerKind::Double),
            &Action::Shortcut {
                modifiers: vec![],
                key: "Enter".to_string(),
            }
        );
        assert_eq!(
            orig_after_copy_edit.get_trigger_action(ButtonId::ConsumerMic, TriggerKind::Long),
            &Action::Passthrough
        );

        // 반대로 원본 수정/제거도 복사본에 영향을 주지 않아야 함
        cfg.switch_profile("원본프로필").unwrap();
        cfg.active_profile_mut()
            .set_trigger_action(ButtonId::ConsumerOk, TriggerKind::Long, Action::Passthrough)
            .unwrap();
        let copy_after_orig_edit = cfg.profiles.iter().find(|p| p.name == "복사본").unwrap();
        assert_eq!(
            copy_after_orig_edit.get_trigger_action(ButtonId::ConsumerOk, TriggerKind::Long),
            &Action::Launch {
                program: "notepad.exe".to_string(),
                args: "--new".to_string(),
            }
        );
        assert_eq!(
            copy_after_orig_edit.get_trigger_action(ButtonId::KeyMenu, TriggerKind::Double),
            &Action::Block
        );
    }

    #[test]
    fn clone_profile_empty_and_activate_flag() {
        let mut cfg = Config::default();
        cfg.active_profile_mut()
            .set_trigger_action(ButtonId::KeyDel, TriggerKind::Single, Action::Block)
            .unwrap();

        cfg.clone_profile(None, "빈비활성", false).unwrap();
        assert_eq!(cfg.active_profile, "Default");
        let inactive = cfg.profiles.iter().find(|p| p.name == "빈비활성").unwrap();
        assert!(inactive.mappings.is_empty());
        assert!(inactive.double_press_mappings.is_empty());
        assert!(inactive.long_press_mappings.is_empty());

        cfg.clone_profile(None, "빈활성", true).unwrap();
        assert_eq!(cfg.active_profile, "빈활성");
        let active = cfg.active_profile_ref();
        assert!(active.mappings.is_empty());
        assert!(active.double_press_mappings.is_empty());
        assert!(active.long_press_mappings.is_empty());
    }

    #[test]
    fn clone_profile_rejects_invalid_inputs_without_mutating_state() {
        let mut cfg = Config::default();
        cfg.active_profile_mut()
            .set_trigger_action(ButtonId::KeyMenu, TriggerKind::Double, Action::Block)
            .unwrap();
        let snapshot = cfg.clone();

        for (src, new_name, activate) in [
            (None, "", true),
            (None, "   ", false),
            (Some("Default"), "", true),
            (None, "Default", true),
            (Some("Default"), " Default ", false),
            (Some("MissingProfile"), "NewName", true),
            (Some(""), "NewName", true),
        ] {
            assert!(
                cfg.clone_profile(src, new_name, activate).is_err(),
                "expected error for src={:?}, new_name={:?}",
                src,
                new_name
            );
            assert_eq!(cfg, snapshot, "config mutated on failed clone_profile");
        }
    }

    #[test]
    fn all_10_languages_roundtrip_and_localize_without_mutating_config() {
        let alias_cases = [
            ("ko-KR", "ko"),
            ("en_US", "en"),
            ("ja-JP", "ja"),
            ("zh_CN", "zh-CN"),
            ("zh-Hans-SG", "zh-CN"),
            ("zh-HK", "zh-TW"),
            ("es-MX", "es"),
            ("de-DE", "de"),
            ("fr-CA", "fr"),
            ("pt", "pt-BR"),
            ("ru-RU", "ru"),
        ];
        for (raw, expected) in alias_cases {
            let payload = format!(
                r#"{{"version":1,"language":"{}","active_profile":"기본","profiles":[{{"name":"기본","mappings":{{"consumer_mic":{{"type":"block"}}}}}}]}}"#,
                raw
            );
            let cfg = Config::from_json_str(&payload).unwrap();
            assert_eq!(cfg.language, expected);
            assert_eq!(cfg.active_profile, "기본");
            assert_eq!(cfg.target_devices[0].label, "G10S Pro BT (2.4G Adapter)");
            assert_eq!(cfg.active_mappings_map().len(), 1);

            let roundtrip = Config::from_json_str(&cfg.to_json_pretty()).unwrap();
            assert_eq!(roundtrip.language, expected);
            assert_eq!(roundtrip.active_profile, "기본");

            let loc_prof = localized_profile_name_for_lang(&cfg.active_profile, expected);
            assert!(!loc_prof.is_empty());
            let loc_dev = localized_device_label_for_lang(&cfg.target_devices[0].label, expected);
            assert!(loc_dev.starts_with("G10S Pro BT ("));
        }
    }

    #[test]
    fn advanced_mode_defaults_compat_validation_and_lossless_toggle() {
        let def_cfg = Config::default();
        assert!(!def_cfg.advanced_mode);

        // 생략 및 null -> false 하위 호환
        let omitted = r#"{"version":1,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#;
        assert!(!Config::from_json_str(omitted).unwrap().advanced_mode);
        let null_val = r#"{"version":1,"advanced_mode":null,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#;
        assert!(!Config::from_json_str(null_val).unwrap().advanced_mode);

        // 비bool 타입 거부
        for bad in [
            r#"{"version":1,"advanced_mode":1,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
            r#"{"version":1,"advanced_mode":"true","active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
            r#"{"version":1,"advanced_mode":[],"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
            r#"{"version":1,"advanced_mode":{},"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
        ] {
            assert!(Config::from_json_str(bad).is_err(), "expected error for {}", bad);
        }

        // 기존 매핑·트리거·타이밍·장치 목록이 채워진 상태에서 false <-> true 전환 시 100% 무손실
        let mut cfg = Config::default();
        cfg.double_press_ms = 310;
        cfg.long_press_ms = 550;
        cfg.target_devices.push(TargetDeviceEntry {
            vid_pid: VidPid::parse_hex_pair("0162:0407").unwrap(),
            label: "G10S Pro BLE".to_string(),
        });
        cfg.add_profile("영상").unwrap();
        cfg.active_profile_mut()
            .set_trigger_action(
                ButtonId::ConsumerMic,
                TriggerKind::Single,
                Action::Shortcut {
                    modifiers: vec![crate::actions::Modifier::Ctrl, crate::actions::Modifier::Shift],
                    key: "M".to_string(),
                },
            )
            .unwrap();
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
        cfg.active_profile_mut()
            .set_trigger_action(ButtonId::ConsumerOk, TriggerKind::Long, Action::Block)
            .unwrap();

        let snap_profiles = cfg.profiles.clone();
        let snap_targets = cfg.target_devices.clone();

        cfg.advanced_mode = true;
        let round_true = Config::from_json_str(&cfg.to_json_pretty()).unwrap();
        assert!(round_true.advanced_mode);
        assert_eq!(round_true.profiles, snap_profiles);
        assert_eq!(round_true.target_devices, snap_targets);
        assert_eq!(round_true.double_press_ms, 310);
        assert_eq!(round_true.long_press_ms, 550);

        let mut back = round_true;
        back.advanced_mode = false;
        let round_false = Config::from_json_str(&back.to_json_pretty()).unwrap();
        assert!(!round_false.advanced_mode);
        assert_eq!(round_false.profiles, snap_profiles);
        assert_eq!(round_false.target_devices, snap_targets);
        assert_eq!(round_false.double_press_ms, 310);
        assert_eq!(round_false.long_press_ms, 550);
    }
}
