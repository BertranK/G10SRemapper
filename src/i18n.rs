//! 확장형 상위 10개 언어 다중언어(i18n) 단일 진실 소스 및 로케일 로더.

use std::sync::OnceLock;

use crate::actions::{format_shortcut, Action};
use crate::json::{parse_json, to_json_compact, JsonValue};
use crate::trigger_engine::TriggerKind;

pub const DEFAULT_LANGUAGE: &str = "en";
pub const FALLBACK_LANGUAGE: &str = "en";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LanguageMeta {
    pub code: &'static str,
    pub native_name: &'static str,
    pub english_name: &'static str,
    pub badge: &'static str,
    pub dir: &'static str,
    pub locale_json: &'static str,
}

/// 지원 언어 단일 진실 소스 레지스트리 (전부 LTR).
/// 새 언어 추가 시 `src/locales/<code>.json` 파일 1개와 아래 배열 1줄을 추가하면
/// GUI 드롭다운, `/api/locale`, `/api/status`, 트레이 메뉴가 자동으로 확장된다.
pub const SUPPORTED_LANGUAGES: &[LanguageMeta] = &[
    LanguageMeta {
        code: "en",
        native_name: "English",
        english_name: "English",
        badge: "EN",
        dir: "ltr",
        locale_json: include_str!("locales/en.json"),
    },
    LanguageMeta {
        code: "ko",
        native_name: "한국어",
        english_name: "Korean",
        badge: "KO",
        dir: "ltr",
        locale_json: include_str!("locales/ko.json"),
    },
    LanguageMeta {
        code: "ja",
        native_name: "日本語",
        english_name: "Japanese",
        badge: "JA",
        dir: "ltr",
        locale_json: include_str!("locales/ja.json"),
    },
    LanguageMeta {
        code: "zh-CN",
        native_name: "简体中文",
        english_name: "Chinese (Simplified)",
        badge: "简",
        dir: "ltr",
        locale_json: include_str!("locales/zh-CN.json"),
    },
    LanguageMeta {
        code: "zh-TW",
        native_name: "繁體中文",
        english_name: "Chinese (Traditional)",
        badge: "繁",
        dir: "ltr",
        locale_json: include_str!("locales/zh-TW.json"),
    },
    LanguageMeta {
        code: "es",
        native_name: "Español",
        english_name: "Spanish",
        badge: "ES",
        dir: "ltr",
        locale_json: include_str!("locales/es.json"),
    },
    LanguageMeta {
        code: "de",
        native_name: "Deutsch",
        english_name: "German",
        badge: "DE",
        dir: "ltr",
        locale_json: include_str!("locales/de.json"),
    },
    LanguageMeta {
        code: "fr",
        native_name: "Français",
        english_name: "French",
        badge: "FR",
        dir: "ltr",
        locale_json: include_str!("locales/fr.json"),
    },
    LanguageMeta {
        code: "pt-BR",
        native_name: "Português",
        english_name: "Portuguese (Brazil)",
        badge: "PT",
        dir: "ltr",
        locale_json: include_str!("locales/pt-BR.json"),
    },
    LanguageMeta {
        code: "ru",
        native_name: "Русский",
        english_name: "Russian",
        badge: "RU",
        dir: "ltr",
        locale_json: include_str!("locales/ru.json"),
    },
];

fn parsed_locales() -> &'static Vec<(&'static str, JsonValue)> {
    static CACHE: OnceLock<Vec<(&'static str, JsonValue)>> = OnceLock::new();
    CACHE.get_or_init(|| {
        SUPPORTED_LANGUAGES
            .iter()
            .map(|meta| {
                let val = parse_json(meta.locale_json)
                    .unwrap_or_else(|e| panic!("invalid locale json '{}': {}", meta.code, e));
                (meta.code, val)
            })
            .collect()
    })
}

fn has_valid_subtag_tail(tail: &str) -> bool {
    !tail.is_empty()
        && !tail.starts_with('-')
        && !tail.ends_with('-')
        && !tail.contains("--")
        && tail.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn matches_lang_or_region(norm: &str, primary: &str) -> bool {
    if norm == primary {
        return true;
    }
    if let Some(rest) = norm.strip_prefix(primary) {
        if let Some(tail) = rest.strip_prefix('-') {
            return has_valid_subtag_tail(tail);
        }
    }
    false
}

/// 입력 언어 코드/지역 별칭을 정규화하고, 미지원 코드는 명확한 에러를 반환한다.
pub fn normalize_language(raw: &str) -> Result<String, String> {
    let norm = raw.trim().to_ascii_lowercase().replace('_', "-");
    if norm.is_empty() {
        return Err("Unsupported language: '' (empty string is not allowed)".to_string());
    }

    if matches_lang_or_region(&norm, "ko") {
        return Ok("ko".to_string());
    }
    if matches_lang_or_region(&norm, "en") {
        return Ok("en".to_string());
    }
    if matches_lang_or_region(&norm, "ja") {
        return Ok("ja".to_string());
    }
    if norm == "zh"
        || norm == "zh-cn"
        || norm == "zh-sg"
        || matches_lang_or_region(&norm, "zh-hans")
    {
        return Ok("zh-CN".to_string());
    }
    if norm == "zh-tw"
        || norm == "zh-hk"
        || norm == "zh-mo"
        || matches_lang_or_region(&norm, "zh-hant")
    {
        return Ok("zh-TW".to_string());
    }
    if matches_lang_or_region(&norm, "es") {
        return Ok("es".to_string());
    }
    if matches_lang_or_region(&norm, "de") {
        return Ok("de".to_string());
    }
    if matches_lang_or_region(&norm, "fr") {
        return Ok("fr".to_string());
    }
    if matches_lang_or_region(&norm, "pt") {
        return Ok("pt-BR".to_string());
    }
    if matches_lang_or_region(&norm, "ru") {
        return Ok("ru".to_string());
    }

    let codes: Vec<&str> = SUPPORTED_LANGUAGES.iter().map(|l| l.code).collect();
    Err(format!(
        "Unsupported language: '{}' (supported: {})",
        raw,
        codes.join(", ")
    ))
}

pub fn normalize_language_or_default(raw: &str) -> String {
    normalize_language(raw).unwrap_or_else(|_| DEFAULT_LANGUAGE.to_string())
}

pub fn find_language_meta(raw: &str) -> Option<&'static LanguageMeta> {
    let norm = normalize_language(raw).ok()?;
    SUPPORTED_LANGUAGES.iter().find(|l| l.code == norm)
}

pub fn language_meta(code: &str) -> &'static LanguageMeta {
    find_language_meta(code)
        .or_else(|| SUPPORTED_LANGUAGES.iter().find(|l| l.code == FALLBACK_LANGUAGE))
        .unwrap_or(&SUPPORTED_LANGUAGES[0])
}

pub fn locale_json_value(lang: &str) -> &'static JsonValue {
    let code = language_meta(lang).code;
    let locales = parsed_locales();
    locales
        .iter()
        .find(|(c, _)| *c == code)
        .or_else(|| locales.iter().find(|(c, _)| *c == FALLBACK_LANGUAGE))
        .map(|(_, v)| v)
        .expect("fallback locale must exist")
}

pub fn locale_json_compact(lang: &str) -> String {
    to_json_compact(locale_json_value(lang))
}

pub fn language_meta_json(meta: &LanguageMeta) -> JsonValue {
    JsonValue::object(vec![
        ("code", JsonValue::String(meta.code.to_string())),
        (
            "native_name",
            JsonValue::String(meta.native_name.to_string()),
        ),
        (
            "english_name",
            JsonValue::String(meta.english_name.to_string()),
        ),
        ("badge", JsonValue::String(meta.badge.to_string())),
        ("dir", JsonValue::String(meta.dir.to_string())),
    ])
}

pub fn supported_languages_json() -> JsonValue {
    JsonValue::Array(
        SUPPORTED_LANGUAGES
            .iter()
            .map(language_meta_json)
            .collect(),
    )
}

/// 활성 언어 로케일에서 문자열을 조회하고, 누락 시 `en` 폴백을 반환한다.
pub fn tr(lang: &str, key: &str) -> &'static str {
    locale_json_value(lang)
        .get(key)
        .and_then(|v| v.as_str())
        .or_else(|| {
            locale_json_value(FALLBACK_LANGUAGE)
                .get(key)
                .and_then(|v| v.as_str())
        })
        .unwrap_or("")
}

pub fn tr_nested(lang: &str, section: &str, key: &str) -> &'static str {
    locale_json_value(lang)
        .get(section)
        .and_then(|obj| obj.get(key))
        .and_then(|v| v.as_str())
        .or_else(|| {
            locale_json_value(FALLBACK_LANGUAGE)
                .get(section)
                .and_then(|obj| obj.get(key))
                .and_then(|v| v.as_str())
        })
        .unwrap_or("")
}

pub fn tr_fmt(lang: &str, key: &str, vars: &[(&str, &str)]) -> String {
    let mut out = tr(lang, key).to_string();
    for (name, val) in vars {
        let placeholder = format!("{{{}}}", name);
        out = out.replace(&placeholder, val);
    }
    out
}

/// 인라인 `<script>` 내부 JSON 삽입 시 `</script>`, HTML 주석, JS 줄바꿈 문자를 안전 이스케이프한다.
pub fn escape_json_for_inline_script(raw_json: &str) -> String {
    let mut out = String::with_capacity(raw_json.len() + 32);
    for ch in raw_json.chars() {
        match ch {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn escape_html_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn describe_action(lang: &str, action: &Action) -> String {
    match action {
        Action::Passthrough => tr(lang, "passthroughShort").to_string(),
        Action::Block => tr(lang, "blockShort").to_string(),
        Action::Shortcut { modifiers, key } => format!(
            "{}{}",
            tr(lang, "apiActionShortcutPrefix"),
            format_shortcut(modifiers, key)
        ),
        Action::Mouse { action } => tr_nested(lang, "mouseActions", action.as_str()).to_string(),
        Action::Media { action } => tr_nested(lang, "mediaActions", action.as_str()).to_string(),
        Action::Launch { program, args } => {
            let prefix = tr(lang, "apiActionLaunchPrefix");
            if args.trim().is_empty() {
                format!("{}{}", prefix, program)
            } else {
                format!("{}{} {}", prefix, program, args)
            }
        }
    }
}

pub fn trigger_monitor_tag(lang: &str, trigger: TriggerKind) -> String {
    let key = match trigger {
        TriggerKind::Single => "trigMonitorSingle",
        TriggerKind::Double => "trigMonitorDouble",
        TriggerKind::Long => "trigMonitorLong",
    };
    format!("[{}]", tr(lang, key))
}

pub fn localize_mi02_success(lang: &str, install_winusb: bool, raw_msg: &str) -> String {
    let detail = raw_msg
        .split_once(": ")
        .map(|(_, d)| d.trim())
        .unwrap_or(raw_msg.trim());
    let lower = raw_msg.to_ascii_lowercase();
    let needs_reboot = raw_msg.contains("재부팅 후")
        || raw_msg.contains("재부팅 필요")
        || (lower.contains("reboot required") && !lower.contains("no reboot"));
    let key = match (install_winusb, needs_reboot) {
        (true, false) => "apiMi02InstallDoneFmt",
        (true, true) => "apiMi02InstallDoneRebootFmt",
        (false, false) => "apiMi02RestoreDoneFmt",
        (false, true) => "apiMi02RestoreDoneRebootFmt",
    };
    tr_fmt(lang, key, &[("detail", detail)])
}

pub fn localize_mi02_error(lang: &str, raw_err: &str) -> String {
    let lower = raw_err.to_ascii_lowercase();
    if raw_err.contains("관리자 권한") || lower.contains("administrator privileges") {
        tr(lang, "apiMi02ErrAdminRequired").to_string()
    } else if raw_err.contains("MI_02")
        && (raw_err.contains("찾지 못했습니다")
            || lower.contains("not found")
            || lower.contains("no connected target"))
    {
        tr(lang, "apiMi02ErrNoDevice").to_string()
    } else if (lower.contains("winusb.inf") || lower.contains("input.inf"))
        && (raw_err.contains("찾을 수 없습니다") || lower.contains("not found"))
    {
        tr(lang, "apiMi02ErrInfMissing").to_string()
    } else {
        tr_fmt(lang, "apiMi02FailedFmt", &[("detail", raw_err)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    fn collect_placeholders(s: &str) -> BTreeSet<String> {
        let mut set = BTreeSet::new();
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'{' {
                if let Some(rel_end) = s[i + 1..].find('}') {
                    let name = &s[i + 1..i + 1 + rel_end];
                    if !name.is_empty()
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    {
                        set.insert(name.to_string());
                        i += 1 + rel_end + 1;
                        continue;
                    }
                }
            }
            i += 1;
        }
        set
    }

    fn verify_parity(ref_val: &JsonValue, cur_val: &JsonValue, lang: &str, path: &str) {
        match (ref_val, cur_val) {
            (JsonValue::Object(ref_pairs), JsonValue::Object(cur_pairs)) => {
                let ref_map: BTreeMap<&str, &JsonValue> =
                    ref_pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
                let cur_map: BTreeMap<&str, &JsonValue> =
                    cur_pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();

                for k in ref_map.keys() {
                    assert!(
                        cur_map.contains_key(k),
                        "[{}] missing key: {}.{}",
                        lang,
                        path,
                        k
                    );
                }
                for k in cur_map.keys() {
                    assert!(
                        ref_map.contains_key(k),
                        "[{}] extra key not in en: {}.{}",
                        lang,
                        path,
                        k
                    );
                }
                for (k, rv) in ref_map {
                    let cv = cur_map[k];
                    let next_path = if path.is_empty() {
                        k.to_string()
                    } else {
                        format!("{}.{}", path, k)
                    };
                    verify_parity(rv, cv, lang, &next_path);
                }
            }
            (JsonValue::String(rs), JsonValue::String(cs)) => {
                assert!(
                    !cs.trim().is_empty(),
                    "[{}] empty translation at {}",
                    lang,
                    path
                );
                let rp = collect_placeholders(rs);
                let cp = collect_placeholders(cs);
                assert_eq!(
                    rp, cp,
                    "[{}] placeholder mismatch at {}: en={:?} vs {}={:?}",
                    lang, path, rp, lang, cp
                );
            }
            _ => panic!(
                "[{}] unexpected or mismatched JSON value type at {}",
                lang, path
            ),
        }
    }

    #[test]
    fn all_10_locales_parse_and_match_en_schema_100_percent() {
        assert_eq!(SUPPORTED_LANGUAGES.len(), 10);
        let ref_en = locale_json_value("en");
        let mut seen_codes = BTreeSet::new();

        for meta in SUPPORTED_LANGUAGES {
            assert!(
                seen_codes.insert(meta.code),
                "duplicate language code: {}",
                meta.code
            );
            assert_eq!(meta.dir, "ltr");
            let val = parse_json(meta.locale_json)
                .unwrap_or_else(|e| panic!("failed to parse {}: {}", meta.code, e));
            verify_parity(ref_en, &val, meta.code, "");

            // win32::is_app_window_match 창 매칭 불변식: 반드시 "G10S Remapper — " 접두사 유지
            let doc_title = tr(meta.code, "documentTitle");
            assert!(
                doc_title.starts_with("G10S Remapper — "),
                "[{}] documentTitle must start with 'G10S Remapper — ', got '{}'",
                meta.code,
                doc_title
            );

            for adv_key in [
                "lblAdvancedMode",
                "advancedModeTitle",
                "toastAdvancedOn",
                "toastAdvancedOff",
                "shortcutCurrentLabel",
                "shortcutUnset",
                "simpleSettingsCardTitle",
            ] {
                let s = val.get(adv_key).and_then(|x| x.as_str()).unwrap_or("");
                assert!(!s.trim().is_empty(), "[{}] missing {}", meta.code, adv_key);
            }

            // 18개 지원 버튼 + 3개 미지원 버튼 키 모두 존재 확인
            for b in crate::buttons::ALL_BUTTONS {
                let lbl = val
                    .get("buttons")
                    .and_then(|o| o.get(b.key))
                    .and_then(|o| o.get("label"))
                    .and_then(|s| s.as_str())
                    .unwrap_or("");
                let desc = val
                    .get("buttons")
                    .and_then(|o| o.get(b.key))
                    .and_then(|o| o.get("description"))
                    .and_then(|s| s.as_str())
                    .unwrap_or("");
                assert!(!lbl.is_empty(), "[{}] missing button label {}", meta.code, b.key);
                assert!(
                    !desc.is_empty(),
                    "[{}] missing button description {}",
                    meta.code,
                    b.key
                );
            }
            for u in crate::buttons::UNSUPPORTED_BUTTONS {
                let lbl = val
                    .get("unsupportedButtons")
                    .and_then(|o| o.get(u.key))
                    .and_then(|o| o.get("label"))
                    .and_then(|s| s.as_str())
                    .unwrap_or("");
                let reason = val
                    .get("unsupportedButtons")
                    .and_then(|o| o.get(u.key))
                    .and_then(|o| o.get("reason"))
                    .and_then(|s| s.as_str())
                    .unwrap_or("");
                assert!(
                    !lbl.is_empty() && !reason.is_empty(),
                    "[{}] missing unsupported button {}",
                    meta.code,
                    u.key
                );
            }
        }
    }

    #[test]
    fn normalize_language_accepts_canonical_aliases_and_rejects_invalid() {
        let valid_cases = [
            ("ko", "ko"),
            ("KO", "ko"),
            (" ko-KR ", "ko"),
            ("en", "en"),
            (" en_US ", "en"),
            ("en-GB", "en"),
            ("ja", "ja"),
            ("ja-JP", "ja"),
            ("zh", "zh-CN"),
            ("zh-cn", "zh-CN"),
            ("zh_CN", "zh-CN"),
            ("zh-Hans", "zh-CN"),
            ("zh-Hans-SG", "zh-CN"),
            ("zh-SG", "zh-CN"),
            ("zh-TW", "zh-TW"),
            ("zh_tw", "zh-TW"),
            ("zh-HK", "zh-TW"),
            ("zh-MO", "zh-TW"),
            ("zh-Hant", "zh-TW"),
            ("zh-Hant-TW", "zh-TW"),
            ("es", "es"),
            ("es-419", "es"),
            ("de", "de"),
            ("de-AT", "de"),
            ("fr", "fr"),
            ("fr-CA", "fr"),
            ("pt", "pt-BR"),
            ("pt-br", "pt-BR"),
            ("pt_BR", "pt-BR"),
            ("pt-PT", "pt-BR"),
            ("ru", "ru"),
            ("ru-RU", "ru"),
        ];
        for (raw, expected) in valid_cases {
            assert_eq!(
                normalize_language(raw).as_deref(),
                Ok(expected),
                "raw='{}'",
                raw
            );
        }

        for bad in ["", "   ", "jp", "invalid", "ko-", "en--US", "zh-XX", "kr", "it"] {
            assert!(normalize_language(bad).is_err(), "expected err for '{}'", bad);
        }
    }

    #[test]
    fn inline_script_escape_neutralizes_script_tags_and_separators() {
        let escaped = escape_json_for_inline_script("{\"x\":\"</script>&\u{2028}\u{2029}>\"}");
        assert!(!escaped.contains("</script>"));
        assert!(!escaped.contains('<'));
        assert!(!escaped.contains('>'));
        assert!(!escaped.contains('&'));
        assert!(escaped.contains("\\u003c/script\\u003e"));
        assert!(escaped.contains("\\u2028\\u2029"));
    }

    #[test]
    fn action_and_mi02_messages_localize_across_all_10_languages() {
        let act = Action::Shortcut {
            modifiers: vec![crate::actions::Modifier::Ctrl],
            key: "E".to_string(),
        };
        for meta in SUPPORTED_LANGUAGES {
            let desc = describe_action(meta.code, &act);
            assert!(desc.contains("Ctrl + E"), "[{}] {}", meta.code, desc);
            let tag = trigger_monitor_tag(meta.code, TriggerKind::Double);
            assert!(tag.starts_with('[') && tag.ends_with(']'));

            for raw_ok in [
                "MI_02 WinUSB 단독 격리 완료 (재부팅 불필요, 1개): USB\\VID_1915&PID_1025&MI_02\\6&123",
                "MI_02 WinUSB isolation enabled (no reboot required, 1 device): USB\\VID_1915&PID_1025&MI_02\\6&123",
                "MI_02 WinUSB isolation enabled (1 device, reboot required for some changes): USB\\VID_1915&PID_1025&MI_02\\6&123",
            ] {
                let ok_msg = localize_mi02_success(meta.code, true, raw_ok);
                assert!(
                    ok_msg.contains("USB\\VID_1915&PID_1025&MI_02\\6&123"),
                    "[{}] {}",
                    meta.code,
                    ok_msg
                );
            }
            for raw_err in [
                "관리자 권한(UAC 승격)이 필요합니다. 관리자 권한으로 다시 실행하세요.",
                "Administrator privileges (UAC elevation) are required. Run as administrator.",
                "No connected target USB MI_02 keyboard interface found.",
                "Built-in Windows winusb.inf not found: C:\\Windows\\INF\\winusb.inf",
            ] {
                let err_msg = localize_mi02_error(meta.code, raw_err);
                assert!(!err_msg.is_empty(), "[{}] empty error for {}", meta.code, raw_err);
            }
        }
    }

    #[test]
    fn default_language_is_en_and_first_in_supported_order() {
        assert_eq!(DEFAULT_LANGUAGE, "en");
        assert_eq!(FALLBACK_LANGUAGE, "en");
        let codes: Vec<&str> = SUPPORTED_LANGUAGES.iter().map(|l| l.code).collect();
        assert_eq!(
            codes,
            vec![
                "en", "ko", "ja", "zh-CN", "zh-TW", "es", "de", "fr", "pt-BR", "ru"
            ]
        );
        for fallback_input in ["", "   ", "jp", "unknown", "it", "zh-XX"] {
            assert_eq!(
                normalize_language_or_default(fallback_input),
                "en",
                "expected 'en' fallback for '{}'",
                fallback_input
            );
        }
        assert_eq!(normalize_language_or_default("ko-KR"), "ko");
        assert_eq!(normalize_language_or_default("en_US"), "en");
    }
}
