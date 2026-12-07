//! 설정(config.json), 프로필 관리, 기본값 마이그레이션 및 원자적 저장.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::actions::Action;
use crate::buttons::ButtonId;
use crate::device_match::VidPid;
use crate::json::{parse_json, to_json_pretty, JsonValue};

pub const CURRENT_CONFIG_VERSION: u32 = 1;
pub const DEFAULT_LANGUAGE: &str = "ko";

pub fn normalize_language(raw: &str) -> Result<String, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ko" => Ok("ko".to_string()),
        "en" => Ok("en".to_string()),
        _ => Err(format!(
            "지원하지 않는 언어 설정: '{}' ('ko' 또는 'en'만 지원)",
            raw
        )),
    }
}

// Rust-side mirror of UI's localizeDeviceLabel; exercised directly by unit tests.
#[allow(dead_code)]
pub fn localized_device_label(label: &str, is_english: bool) -> String {
    let trimmed = label.trim();
    if is_english {
        if trimmed == "사용자 지정 장치" {
            return "Custom Device".to_string();
        }
        label.replace("2.4G 어댑터", "2.4G Adapter")
    } else {
        if trimmed == "Custom Device" {
            return "사용자 지정 장치".to_string();
        }
        label
            .replace("2.4G Adapter", "2.4G 어댑터")
            .replace("2.4G adapter", "2.4G 어댑터")
    }
}

pub fn localized_profile_name<'a>(name: &'a str, is_english: bool) -> &'a str {
    if is_english && name == "기본" {
        "Default"
    } else {
        name
    }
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
            .ok_or_else(|| "target_devices 항목에 'vid_pid'가 없습니다".to_string())?;
        let vid_pid = VidPid::parse_hex_pair(vp_str)?;
        let label = v
            .get("label")
            .and_then(|x| x.as_str())
            .unwrap_or("사용자 지정 장치")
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
}

impl Profile {
    pub fn empty_default(name: &str) -> Self {
        Profile {
            name: name.to_string(),
            mappings: BTreeMap::new(),
        }
    }

    #[cfg(test)]
    pub fn get_action(&self, button: ButtonId) -> &Action {
        self.mappings
            .get(button.key())
            .unwrap_or(&Action::Passthrough)
    }

    pub fn set_action(&mut self, button: ButtonId, action: Action) -> Result<(), String> {
        action.validate()?;
        if action.is_passthrough() {
            self.mappings.remove(button.key());
        } else {
            self.mappings.insert(button.key().to_string(), action);
        }
        Ok(())
    }

    pub fn to_json(&self) -> JsonValue {
        let mut map_pairs = Vec::new();
        for (k, act) in &self.mappings {
            if !act.is_passthrough() {
                map_pairs.push((k.clone(), act.to_json()));
            }
        }
        JsonValue::object(vec![
            ("name", JsonValue::String(self.name.clone())),
            ("mappings", JsonValue::Object(map_pairs)),
        ])
    }

    pub fn from_json(v: &JsonValue) -> Result<Self, String> {
        let name = v
            .get("name")
            .and_then(|x| x.as_str())
            .ok_or_else(|| "프로필에 'name'이 없습니다".to_string())?
            .trim()
            .to_string();
        if name.is_empty() {
            return Err("프로필 이름은 비어 있을 수 없습니다".to_string());
        }
        let mut mappings = BTreeMap::new();
        if let Some(m_obj) = v.get("mappings").and_then(|x| x.as_object()) {
            for (k, av) in m_obj {
                if ButtonId::from_key(k).is_none() {
                    return Err(format!("알 수 없는 버튼 키: '{}'", k));
                }
                let act = Action::from_json(av)?;
                if !act.is_passthrough() {
                    mappings.insert(k.clone(), act);
                }
            }
        }
        Ok(Profile { name, mappings })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub version: u32,
    pub language: String,
    pub active_profile: String,
    pub target_devices: Vec<TargetDeviceEntry>,
    pub profiles: Vec<Profile>,
}

impl Default for Config {
    /// 초기/기본 상태는 어떤 프리셋 매핑도 걸지 않고 100% 원본 유지(Passthrough)한다.
    fn default() -> Self {
        Config {
            version: CURRENT_CONFIG_VERSION,
            language: DEFAULT_LANGUAGE.to_string(),
            active_profile: "기본".to_string(),
            target_devices: vec![TargetDeviceEntry {
                vid_pid: VidPid::DEFAULT_G10S,
                label: "G10S Pro BT (2.4G 어댑터)".to_string(),
            }],
            profiles: vec![Profile::empty_default("기본")],
        }
    }
}

impl Config {
    pub fn is_english(&self) -> bool {
        self.language == "en"
    }

    pub fn validate_and_migrate(&mut self) -> Result<(), String> {
        if self.version == 0 {
            self.version = CURRENT_CONFIG_VERSION;
        }
        self.language = normalize_language(&self.language)?;
        if self.target_devices.is_empty() {
            self.target_devices.push(TargetDeviceEntry {
                vid_pid: VidPid::DEFAULT_G10S,
                label: "G10S Pro BT (2.4G 어댑터)".to_string(),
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
            self.profiles.push(Profile::empty_default("기본"));
        }

        // 프로필 이름 중복 검사 및 매핑 유효성 검사
        let mut seen_names = std::collections::HashSet::new();
        for p in &mut self.profiles {
            let trimmed = p.name.trim().to_string();
            if trimmed.is_empty() {
                return Err("프로필 이름은 비어 있을 수 없습니다".to_string());
            }
            p.name = trimmed;
            if !seen_names.insert(p.name.clone()) {
                return Err(format!("중복된 프로필 이름: '{}'", p.name));
            }
            let keys: Vec<String> = p.mappings.keys().cloned().collect();
            for k in keys {
                if ButtonId::from_key(&k).is_none() {
                    return Err(format!("알 수 없는 버튼 키: '{}'", k));
                }
            }
            p.mappings.retain(|_, act| !act.is_passthrough());
            for act in p.mappings.values() {
                act.validate()?;
            }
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

    pub fn target_vid_pids(&self) -> Vec<VidPid> {
        self.target_devices.iter().map(|d| d.vid_pid).collect()
    }

    pub fn switch_profile(&mut self, name: &str) -> Result<(), String> {
        if self.profiles.iter().any(|p| p.name == name) {
            self.active_profile = name.to_string();
            Ok(())
        } else {
            Err(format!("존재하지 않는 프로필: '{}'", name))
        }
    }

    #[cfg(test)]
    pub fn add_profile(&mut self, name: &str) -> Result<(), String> {
        let t = name.trim();
        if t.is_empty() {
            return Err("프로필 이름을 입력하세요".to_string());
        }
        if self.profiles.iter().any(|p| p.name == t) {
            return Err(format!("이미 존재하는 프로필 이름입니다: '{}'", t));
        }
        self.profiles.push(Profile::empty_default(t));
        self.active_profile = t.to_string();
        Ok(())
    }

    #[cfg(test)]
    pub fn rename_profile(&mut self, old_name: &str, new_name: &str) -> Result<(), String> {
        let t = new_name.trim();
        if t.is_empty() {
            return Err("새 프로필 이름을 입력하세요".to_string());
        }
        if old_name != t && self.profiles.iter().any(|p| p.name == t) {
            return Err(format!("이미 존재하는 프로필 이름입니다: '{}'", t));
        }
        let idx = self
            .profiles
            .iter()
            .position(|p| p.name == old_name)
            .ok_or_else(|| format!("존재하지 않는 프로필: '{}'", old_name))?;
        self.profiles[idx].name = t.to_string();
        if self.active_profile == old_name {
            self.active_profile = t.to_string();
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn duplicate_profile(&mut self, source_name: &str, new_name: &str) -> Result<(), String> {
        let t = new_name.trim();
        if t.is_empty() {
            return Err("복제할 프로필 이름을 입력하세요".to_string());
        }
        if self.profiles.iter().any(|p| p.name == t) {
            return Err(format!("이미 존재하는 프로필 이름입니다: '{}'", t));
        }
        let src = self
            .profiles
            .iter()
            .find(|p| p.name == source_name)
            .ok_or_else(|| format!("존재하지 않는 원본 프로필: '{}'", source_name))?
            .clone();
        self.profiles.push(Profile {
            name: t.to_string(),
            mappings: src.mappings,
        });
        self.active_profile = t.to_string();
        Ok(())
    }

    #[cfg(test)]
    pub fn delete_profile(&mut self, name: &str) -> Result<(), String> {
        if self.profiles.len() <= 1 {
            return Err("최소 1개의 프로필은 유지해야 합니다".to_string());
        }
        let idx = self
            .profiles
            .iter()
            .position(|p| p.name == name)
            .ok_or_else(|| format!("존재하지 않는 프로필: '{}'", name))?;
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
            (
                "active_profile",
                JsonValue::String(self.active_profile.clone()),
            ),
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

        let language = match v.get("language") {
            None | Some(JsonValue::Null) => DEFAULT_LANGUAGE.to_string(),
            Some(val) => {
                let s = val.as_str().ok_or_else(|| {
                    "language 필드는 문자열('ko' 또는 'en')이어야 합니다".to_string()
                })?;
                normalize_language(s)?
            }
        };

        let active_profile = v
            .get("active_profile")
            .and_then(|x| x.as_str())
            .unwrap_or("기본")
            .trim()
            .to_string();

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
            active_profile,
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
            .map_err(|e| format!("설정 파일 읽기 실패 ({}): {}", path.display(), e))?;
        match Config::from_json_str(&text) {
            Ok(cfg) => Ok((cfg, None)),
            Err(e) => {
                // 손상된 설정은 백업 후 기본 설정으로 복구
                let backup = path.with_extension("json.bak");
                let _ = fs::copy(path, &backup);
                Ok((
                    Config::default(),
                    Some(format!(
                        "설정 파일 구문 오류로 기본값으로 복구했습니다 ({}): {}",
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
                .map_err(|e| format!("설정 디렉터리 생성 실패: {}", e))?;
        }
        let tmp = path.with_extension("json.tmp");
        let body = self.to_json_pretty();
        {
            let mut f = fs::File::create(&tmp)
                .map_err(|e| format!("임시 설정 파일 생성 실패: {}", e))?;
            f.write_all(body.as_bytes())
                .map_err(|e| format!("임시 설정 파일 쓰기 실패: {}", e))?;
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
        assert_eq!(cfg.active_profile, "기본");
        assert_eq!(cfg.target_vid_pids(), vec![VidPid::DEFAULT_G10S]);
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
        assert_eq!(cfg.language, "ko");
        assert!(!cfg.is_english());
        assert!(cfg.active_mappings_map().is_empty());

        cfg.language = "en".to_string();
        assert!(cfg.is_english());
        let en_json = cfg.to_json_pretty();
        let en_loaded = Config::from_json_str(&en_json).unwrap();
        assert_eq!(en_loaded.language, "en");
        assert!(en_loaded.active_mappings_map().is_empty());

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
        mapped.language = "en".to_string();
        let mapped_en = Config::from_json_str(&mapped.to_json_pretty()).unwrap();
        assert_eq!(mapped_en.language, "en");
        assert_eq!(mapped_en.active_mappings_map().len(), 1);
        assert_eq!(
            mapped_en.active_profile_ref().get_action(ButtonId::ConsumerMic),
            mapped.active_profile_ref().get_action(ButtonId::ConsumerMic)
        );

        let mut back_to_ko = mapped_en;
        back_to_ko.language = "ko".to_string();
        let mapped_ko = Config::from_json_str(&back_to_ko.to_json_pretty()).unwrap();
        assert_eq!(mapped_ko.language, "ko");
        assert_eq!(mapped_ko.active_mappings_map(), mapped.active_mappings_map());
    }

    #[test]
    fn language_omitted_defaults_to_ko() {
        let legacy_no_lang = r#"{
            "version": 1,
            "active_profile": "기본",
            "profiles": [{ "name": "기본", "mappings": {} }]
        }"#;
        let cfg = Config::from_json_str(legacy_no_lang).unwrap();
        assert_eq!(cfg.language, "ko");

        let legacy_null_lang = r#"{
            "version": 1,
            "language": null,
            "active_profile": "기본",
            "profiles": [{ "name": "기본", "mappings": {} }]
        }"#;
        let cfg2 = Config::from_json_str(legacy_null_lang).unwrap();
        assert_eq!(cfg2.language, "ko");
    }

    #[test]
    fn language_validation_normalizes_case_and_rejects_invalid() {
        let upper_en = r#"{
            "version": 1,
            "language": " EN ",
            "active_profile": "기본",
            "profiles": [{ "name": "기본", "mappings": {} }]
        }"#;
        assert_eq!(Config::from_json_str(upper_en).unwrap().language, "en");

        let upper_ko = r#"{
            "version": 1,
            "language": "KO",
            "active_profile": "기본",
            "profiles": [{ "name": "기본", "mappings": {} }]
        }"#;
        assert_eq!(Config::from_json_str(upper_ko).unwrap().language, "ko");

        for bad in [
            r#"{"version":1,"language":"jp","active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
            r#"{"version":1,"language":"","active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
            r#"{"version":1,"language":123,"active_profile":"기본","profiles":[{"name":"기본","mappings":{}}]}"#,
        ] {
            assert!(Config::from_json_str(bad).is_err(), "expected err for {}", bad);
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

        assert_eq!(localized_profile_name("기본", true), "Default");
        assert_eq!(localized_profile_name("기본", false), "기본");
        assert_eq!(localized_profile_name("Media", true), "Media");

        let mut cfg = Config::default();
        cfg.language = "en".to_string();
        assert_eq!(cfg.active_profile, "기본");
        assert!(cfg.active_mappings_map().is_empty());
        assert_eq!(cfg.target_devices[0].label, "G10S Pro BT (2.4G 어댑터)");
    }
}
