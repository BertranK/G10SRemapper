//! 순수 Rust RFC-8259 JSON 파서 및 직렬화기.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            JsonValue::Number(n) if *n >= 0.0 && n.fract() == 0.0 && *n <= (u64::MAX as f64) => {
                Some(*n as u64)
            }
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            JsonValue::Number(n) if n.is_finite() => Some(*n),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(arr) => Some(arr.as_slice()),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, JsonValue)]> {
        match self {
            JsonValue::Object(obj) => Some(obj.as_slice()),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.as_object()?
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    pub fn object(pairs: Vec<(&str, JsonValue)>) -> JsonValue {
        JsonValue::Object(
            pairs
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }
}

impl fmt::Display for JsonValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", to_json_compact(self))
    }
}

pub fn parse_json(input: &str) -> Result<JsonValue, String> {
    let trimmed = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let mut parser = Parser {
        bytes: trimmed.as_bytes(),
        pos: 0,
    };
    parser.skip_ws();
    let val = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(format!(
            "JSON parse error: unexpected trailing data at byte offset {}",
            parser.pos
        ));
    }
    Ok(val)
}

pub fn to_json_compact(val: &JsonValue) -> String {
    let mut out = String::new();
    write_json(val, &mut out, None, 0);
    out
}

pub fn to_json_pretty(val: &JsonValue) -> String {
    let mut out = String::new();
    write_json(val, &mut out, Some(2), 0);
    out.push('\n');
    out
}

fn write_json(val: &JsonValue, out: &mut String, indent: Option<usize>, depth: usize) {
    match val {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(true) => out.push_str("true"),
        JsonValue::Bool(false) => out.push_str("false"),
        JsonValue::Number(n) => {
            if !n.is_finite() {
                out.push_str("null");
            } else if n.fract() == 0.0 && *n >= (i64::MIN as f64) && *n <= (i64::MAX as f64) {
                let iv = *n as i64;
                if iv == 0 && n.is_sign_negative() {
                    out.push_str("0");
                } else {
                    out.push_str(&iv.to_string());
                }
            } else {
                out.push_str(&n.to_string());
            }
        }
        JsonValue::String(s) => write_escaped_str(s, out),
        JsonValue::Array(arr) => {
            if arr.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in arr.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if let Some(ind) = indent {
                    out.push('\n');
                    push_spaces(out, (depth + 1) * ind);
                }
                write_json(item, out, indent, depth + 1);
            }
            if let Some(ind) = indent {
                out.push('\n');
                push_spaces(out, depth * ind);
            }
            out.push(']');
        }
        JsonValue::Object(pairs) => {
            if pairs.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (k, v)) in pairs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if let Some(ind) = indent {
                    out.push('\n');
                    push_spaces(out, (depth + 1) * ind);
                }
                write_escaped_str(k, out);
                out.push(':');
                if indent.is_some() {
                    out.push(' ');
                }
                write_json(v, out, indent, depth + 1);
            }
            if let Some(ind) = indent {
                out.push('\n');
                push_spaces(out, depth * ind);
            }
            out.push('}');
        }
    }
}

fn push_spaces(out: &mut String, count: usize) {
    for _ in 0..count {
        out.push(' ');
    }
}

fn write_escaped_str(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

const MAX_JSON_DEPTH: usize = 64;

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let b = self.bytes.get(self.pos).copied()?;
        self.pos += 1;
        Some(b)
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, String> {
        if depth > MAX_JSON_DEPTH {
            return Err("JSON nesting depth limit exceeded".to_string());
        }
        self.skip_ws();
        let Some(b) = self.peek() else {
            return Err(format!("Unexpected end of input (offset {})", self.pos));
        };
        match b {
            b'n' => self.parse_null(),
            b't' | b'f' => self.parse_bool(),
            b'"' => self.parse_string().map(JsonValue::String),
            b'[' => self.parse_array(depth + 1),
            b'{' => self.parse_object(depth + 1),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(format!(
                "Unexpected character '{}' (offset {})",
                b as char, self.pos
            )),
        }
    }

    fn parse_null(&mut self) -> Result<JsonValue, String> {
        if self.bytes[self.pos..].starts_with(b"null") {
            self.pos += 4;
            Ok(JsonValue::Null)
        } else {
            Err(format!("Invalid literal (offset {})", self.pos))
        }
    }

    fn parse_bool(&mut self) -> Result<JsonValue, String> {
        if self.bytes[self.pos..].starts_with(b"true") {
            self.pos += 4;
            Ok(JsonValue::Bool(true))
        } else if self.bytes[self.pos..].starts_with(b"false") {
            self.pos += 5;
            Ok(JsonValue::Bool(false))
        } else {
            Err(format!("Invalid boolean (offset {})", self.pos))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.next() != Some(b'"') {
            return Err(format!("Expected opening quote for string (offset {})", self.pos));
        }
        let mut raw = Vec::new();
        while let Some(b) = self.next() {
            match b {
                b'"' => {
                    return String::from_utf8(raw)
                        .map_err(|_| "Invalid UTF-8 string".to_string());
                }
                b'\\' => {
                    let Some(esc) = self.next() else {
                        return Err("Incomplete escape sequence".to_string());
                    };
                    match esc {
                        b'"' => raw.push(b'"'),
                        b'\\' => raw.push(b'\\'),
                        b'/' => raw.push(b'/'),
                        b'b' => raw.push(0x08),
                        b'f' => raw.push(0x0c),
                        b'n' => raw.push(b'\n'),
                        b'r' => raw.push(b'\r'),
                        b't' => raw.push(b'\t'),
                        b'u' => {
                            let cp = self.parse_hex4()?;
                            let ch = if (0xD800..=0xDBFF).contains(&cp) {
                                if !self.bytes[self.pos..].starts_with(b"\\u") {
                                    return Err("Lone Unicode high surrogate".to_string());
                                }
                                self.pos += 2;
                                let low = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err("Invalid Unicode low surrogate".to_string());
                                }
                                let combined = 0x10000
                                    + (((cp as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                char::from_u32(combined)
                                    .ok_or_else(|| "Invalid Unicode code point".to_string())?
                            } else {
                                char::from_u32(cp as u32)
                                    .ok_or_else(|| "Invalid Unicode code point".to_string())?
                            };
                            let mut buf = [0u8; 4];
                            raw.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        other => {
                            return Err(format!("Unsupported escape '\\{}'", other as char))
                        }
                    }
                }
                b if b < 0x20 => {
                    return Err(format!(
                        "Unescaped control character (0x{:02X}) not allowed in string",
                        b
                    ));
                }
                b => raw.push(b),
            }
        }
        Err("Unterminated JSON string".to_string())
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("Incomplete \\u hex escape".to_string());
        }
        let s = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| "Invalid \\u escape".to_string())?;
        self.pos += 4;
        u16::from_str_radix(s, 16)
            .map_err(|_| format!("Invalid \\u hex '{}'", s))
    }

    fn parse_number(&mut self) -> Result<JsonValue, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(format!("Leading zero not allowed (offset {})", start));
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(format!("Invalid number (offset {})", start)),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(format!("Missing digits after decimal point (offset {})", self.pos));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(format!("Missing digits in exponent (offset {})", self.pos));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "Invalid number encoding".to_string())?;
        let n = s
            .parse::<f64>()
            .map_err(|_| format!("Failed to parse number: {}", s))?;
        if !n.is_finite() {
            return Err("Non-finite number".to_string());
        }
        Ok(JsonValue::Number(n))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, String> {
        self.pos += 1; // '['
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.next() {
                Some(b',') => continue,
                Some(b']') => return Ok(JsonValue::Array(items)),
                _ => return Err(format!("Expected ',' or ']' in array (offset {})", self.pos)),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, String> {
        self.pos += 1; // '{'
        self.skip_ws();
        let mut pairs = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(pairs));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(format!("Expected object key string (offset {})", self.pos));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.next() != Some(b':') {
                return Err(format!("Missing ':' in object (offset {})", self.pos));
            }
            let val = self.parse_value(depth)?;
            pairs.push((key, val));
            self.skip_ws();
            match self.next() {
                Some(b',') => continue,
                Some(b'}') => return Ok(JsonValue::Object(pairs)),
                _ => return Err(format!("Expected ',' or '}}' in object (offset {})", self.pos)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_korean_and_escapes() {
        let obj = JsonValue::object(vec![
            ("name", JsonValue::String("기본 프로필 \"테스트\"\\경로\n줄바꿈".to_string())),
            ("count", JsonValue::Number(42.0)),
            ("flag", JsonValue::Bool(true)),
            (
                "items",
                JsonValue::Array(vec![JsonValue::Null, JsonValue::Number(-3.5)]),
            ),
        ]);
        let s = to_json_pretty(&obj);
        let parsed = parse_json(&s).expect("should parse pretty json");
        assert_eq!(parsed, obj);
    }

    #[test]
    fn unicode_escape_and_surrogate_pair() {
        let parsed = parse_json(r#"{"txt":"\uAC00\uB098\uD83D\uDE00"}"#).unwrap();
        assert_eq!(parsed.get("txt").and_then(|v| v.as_str()), Some("가나😀"));
    }

    #[test]
    fn rejects_invalid_json() {
        assert!(parse_json("{\"a\": }").is_err());
        assert!(parse_json("{\"a\": 01}").is_err());
        assert!(parse_json("{\"a\": 1} trailing").is_err());
    }
}
