//! Minimal TOML-subset parser used by gish configuration files.
//!
//! Supported syntax (one logical entry per line, `#` comments):
//! - `[provider]`, `[runtime]`, `[output]`, `[repair]` sections
//! - keys: bare `[A-Za-z0-9_-]+` or double-quoted strings (no dotted keys)
//! - values: double-quoted strings, `true`/`false`, integers, floats,
//!   arrays `[v, ...]`, inline tables `{ k = v, ... }` (nested allowed)
//!
//! Explicitly rejected: single-quoted/multiline strings, dates, `nan`/`inf`,
//! dotted keys, duplicate keys within a section, values spanning multiple lines.

use std::collections::BTreeSet;
use std::str::FromStr;

use serde_json::{Map, Value};

use crate::style::ColorChoice;

use super::{FileConfig, OutputFormat, REASONING_EFFORTS, ToolOutputMode};

/// Request-body keys gish computes itself; user values are ignored with a warning.
pub(crate) const GISH_OWNED_BODY_KEYS: &[&str] = &["messages", "tools", "tool_choice", "stream"];
/// Provider keys reserved for future gish features; written values are ignored.
pub(crate) const RESERVED_PROVIDER_KEYS: &[&str] = &["preset", "endpoint"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    Provider,
    Runtime,
    Output,
    Repair,
}

impl Section {
    fn name(self) -> &'static str {
        match self {
            Section::Provider => "provider",
            Section::Runtime => "runtime",
            Section::Output => "output",
            Section::Repair => "repair",
        }
    }
}

/// Parse the supported TOML subset.
pub fn parse(text: &str) -> Result<FileConfig, String> {
    let mut cfg = FileConfig::default();
    let mut section: Option<Section> = None;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            let name = line
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .map(str::trim)
                .ok_or_else(|| format!("line {line_no}: malformed section header"))?;
            if name.contains('.') {
                return Err(format!(
                    "line {line_no}: nested sections like `[{name}]` are not supported; use an inline table instead"
                ));
            }
            section = Some(match name {
                "provider" => Section::Provider,
                "runtime" => Section::Runtime,
                "output" => Section::Output,
                "repair" => Section::Repair,
                other => {
                    return Err(format!(
                        "line {line_no}: unknown section `[{other}]` (expected [provider], [runtime], [output], or [repair])"
                    ));
                }
            });
            seen.clear();
            continue;
        }
        let (raw_key, raw_value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {line_no}: expected `key = value`"))?;
        let key = parse_key_name(raw_key.trim(), line_no)?;
        let raw_value = raw_value.trim();
        let Some(section) = section else {
            return Err(format!(
                "line {line_no}: key `{key}` must be inside [provider], [runtime], [output], or [repair]"
            ));
        };
        if !seen.insert(key.clone()) {
            return Err(format!(
                "line {line_no}: duplicate key `{key}` in [{}]",
                section.name()
            ));
        }
        match section {
            Section::Provider => parse_provider_key(&mut cfg, &key, raw_value, line_no)?,
            Section::Runtime => match key.as_str() {
                "shell" => {
                    let value = parse_string(raw_value)
                        .ok_or_else(|| format!("line {line_no}: value must be a quoted string"))?;
                    cfg.runtime.shell = if value.trim().is_empty() {
                        None
                    } else {
                        Some(value)
                    };
                }
                "max_turns" => {
                    let value: u32 = raw_value.parse().map_err(|_| {
                        format!(
                            "line {line_no}: max_turns must be 0 (unlimited) or a positive integer"
                        )
                    })?;
                    cfg.runtime.max_turns = Some(if value == 0 { None } else { Some(value) });
                }
                "obfuscate_api_key" => {
                    cfg.runtime.obfuscate_api_key = Some(parse_bool(raw_value, &key, line_no)?);
                }
                "enable_tools" => {
                    cfg.runtime.enable_tools = Some(parse_bool(raw_value, &key, line_no)?);
                }
                other => {
                    return Err(format!(
                        "line {line_no}: unknown key `{other}` in [runtime]"
                    ));
                }
            },
            Section::Output => match key.as_str() {
                "metadata" => {
                    cfg.output.metadata = Some(parse_bool(raw_value, &key, line_no)?);
                }
                "thinking" => {
                    cfg.output.thinking = Some(parse_bool(raw_value, &key, line_no)?);
                }
                "format" => {
                    let value = parse_string(raw_value)
                        .ok_or_else(|| format!("line {line_no}: value must be a quoted string"))?;
                    cfg.output.format = Some(
                        OutputFormat::from_str(&value)
                            .map_err(|e| format!("line {line_no}: {e}"))?,
                    );
                }
                "tools" => {
                    let value = parse_string(raw_value)
                        .ok_or_else(|| format!("line {line_no}: value must be a quoted string"))?;
                    cfg.output.tools = Some(
                        ToolOutputMode::from_str(&value)
                            .map_err(|e| format!("line {line_no}: {e}"))?,
                    );
                }
                "color" => {
                    let value = parse_string(raw_value)
                        .ok_or_else(|| format!("line {line_no}: value must be a quoted string"))?;
                    cfg.output.color = Some(
                        ColorChoice::from_str(&value)
                            .map_err(|e| format!("line {line_no}: {e}"))?,
                    );
                }
                other => return Err(format!("line {line_no}: unknown key `{other}` in [output]")),
            },
            Section::Repair => match key.as_str() {
                "invalid_lines" => {
                    cfg.repair.invalid_lines = Some(parse_bool(raw_value, &key, line_no)?);
                }
                "tool_pairing" => {
                    cfg.repair.tool_pairing = Some(parse_bool(raw_value, &key, line_no)?);
                }
                other => {
                    return Err(format!("line {line_no}: unknown key `{other}` in [repair]"));
                }
            },
        }
    }
    Ok(cfg)
}

fn parse_provider_key(
    cfg: &mut FileConfig,
    key: &str,
    raw_value: &str,
    line_no: usize,
) -> Result<(), String> {
    match key {
        "api_key" | "base_url" | "model" | "reasoning_effort" => {
            let value = parse_string(raw_value)
                .ok_or_else(|| format!("line {line_no}: value must be a quoted string"))?;
            match key {
                "base_url" => {
                    if value.is_empty() {
                        return Err(format!("line {line_no}: base_url must not be empty"));
                    }
                    cfg.provider.base_url = Some(value);
                }
                "model" => {
                    if value.is_empty() {
                        return Err(format!("line {line_no}: model must not be empty"));
                    }
                    cfg.provider.model = Some(value);
                }
                "reasoning_effort" => {
                    if !REASONING_EFFORTS.contains(&value.as_str()) {
                        return Err(format!(
                            "line {line_no}: invalid reasoning_effort `{value}` (expected one of: {})",
                            REASONING_EFFORTS.join(", ")
                        ));
                    }
                    cfg.provider.reasoning_effort = Some(value);
                }
                "api_key" => {
                    cfg.provider.api_key = if value.trim().is_empty() {
                        None
                    } else {
                        Some(value)
                    };
                }
                _ => unreachable!(),
            }
        }
        "max_tokens" => {
            let value: u32 = raw_value
                .parse()
                .map_err(|_| format!("line {line_no}: max_tokens must be a positive integer"))?;
            if value == 0 {
                return Err(format!("line {line_no}: max_tokens must be >= 1"));
            }
            cfg.provider.max_tokens = Some(value);
        }
        "headers" => {
            let value = parse_value(raw_value, line_no)?;
            let Value::Object(map) = value else {
                return Err(format!(
                    "line {line_no}: headers must be an inline table of strings"
                ));
            };
            for (name, val) in map {
                let Value::String(val) = val else {
                    return Err(format!(
                        "line {line_no}: header `{name}` must be a string value"
                    ));
                };
                validate_header_name(&name, line_no)?;
                if val.contains('\r') || val.contains('\n') {
                    return Err(format!(
                        "line {line_no}: header `{name}` value must not contain newlines"
                    ));
                }
                cfg.provider.headers.insert(name, val);
            }
        }
        other => {
            // Accepted TOML value for every passthrough key (also validates ignored keys).
            let value = parse_value(raw_value, line_no)?;
            if GISH_OWNED_BODY_KEYS.contains(&other) || RESERVED_PROVIDER_KEYS.contains(&other) {
                cfg.provider.ignored_keys.push(other.to_string());
            } else {
                cfg.provider.body_extras.insert(other.to_string(), value);
            }
        }
    }
    Ok(())
}

fn validate_header_name(name: &str, line_no: usize) -> Result<(), String> {
    if name.is_empty() {
        return Err(format!("line {line_no}: header name must not be empty"));
    }
    let valid = name.chars().all(|c| {
        c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c)
    });
    if !valid {
        return Err(format!("line {line_no}: invalid header name `{name}`"));
    }
    Ok(())
}

/// Parse a key name: bare `[A-Za-z0-9_-]+` or a double-quoted string.
fn parse_key_name(raw: &str, line_no: usize) -> Result<String, String> {
    if raw.starts_with('"') {
        return parse_string(raw)
            .filter(|k| !k.is_empty())
            .ok_or_else(|| format!("line {line_no}: invalid quoted key"));
    }
    if raw.is_empty() {
        return Err(format!("line {line_no}: key must not be empty"));
    }
    if raw.contains('.') {
        return Err(format!(
            "line {line_no}: dotted key `{raw}` is not supported; use an inline table"
        ));
    }
    if raw
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        Ok(raw.to_string())
    } else {
        Err(format!("line {line_no}: invalid key `{raw}`"))
    }
}

pub(crate) fn parse_bool(raw: &str, key: &str, line_no: usize) -> Result<bool, String> {
    match raw {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(format!(
            "line {line_no}: {key} must be `true` or `false`, got `{other}`"
        )),
    }
}

pub(crate) fn strip_comment(line: &str) -> &str {
    // Scan carefully so a `#` inside a quoted string is preserved.
    let mut in_string = false;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '#' => return &line[..i],
            _ => {}
        }
    }
    line
}

pub(crate) fn parse_string(value: &str) -> Option<String> {
    let inner = value.strip_prefix('"')?.strip_suffix('"')?;
    // Reject unescaped quotes; support basic escapes `\"`, `\\`, `\n`, `\t`.
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                _ => return None,
            },
            '"' => return None,
            _ => out.push(ch),
        }
    }
    Some(out)
}

/// Parse one TOML value into JSON (strings, bools, numbers, arrays, inline tables).
///
/// Pure function, single line. Rejects unsupported syntax with a line-numbered error.
pub(crate) fn parse_value(raw: &str, line_no: usize) -> Result<Value, String> {
    let mut parser = ValueParser::new(raw);
    let value = parser.parse_value(line_no)?;
    parser.skip_ws();
    if parser.pos < parser.s.len() {
        return Err(format!(
            "line {line_no}: unexpected trailing characters in value"
        ));
    }
    Ok(value)
}

struct ValueParser<'a> {
    s: &'a str,
    pos: usize,
}

impl<'a> ValueParser<'a> {
    fn new(s: &'a str) -> Self {
        Self { s, pos: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.s[self.pos..]
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.rest().chars().next() {
            if c == ' ' || c == '\t' {
                self.pos += c.len_utf8();
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self, line_no: usize) -> Result<char, String> {
        let c = self
            .peek()
            .ok_or_else(|| format!("line {line_no}: unexpected end of value"))?;
        self.pos += c.len_utf8();
        Ok(c)
    }

    fn parse_value(&mut self, line_no: usize) -> Result<Value, String> {
        self.skip_ws();
        match self.peek() {
            None => Err(format!("line {line_no}: missing value")),
            Some('"') => Ok(Value::String(self.parse_string_token(line_no)?)),
            Some('{') => self.parse_inline_table(line_no),
            Some('[') => self.parse_array(line_no),
            Some('\'') => Err(format!(
                "line {line_no}: single-quoted strings are not supported; use double quotes"
            )),
            Some(_) => self.parse_scalar(line_no),
        }
    }

    fn parse_string_token(&mut self, line_no: usize) -> Result<String, String> {
        let start = self.pos;
        self.pos += 1; // opening quote
        let mut escaped = false;
        loop {
            let Some(c) = self.peek() else {
                return Err(format!("line {line_no}: unterminated string"));
            };
            self.pos += c.len_utf8();
            if escaped {
                escaped = false;
                continue;
            }
            match c {
                '\\' => escaped = true,
                '"' => break,
                _ => {}
            }
        }
        parse_string(&self.s[start..self.pos])
            .ok_or_else(|| format!("line {line_no}: invalid string literal"))
    }

    fn parse_key_token(&mut self, line_no: usize) -> Result<String, String> {
        self.skip_ws();
        if self.peek() == Some('"') {
            let key = self.parse_string_token(line_no)?;
            if key.is_empty() {
                return Err(format!("line {line_no}: key must not be empty"));
            }
            return Ok(key);
        }
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                self.pos += c.len_utf8();
            } else {
                break;
            }
        }
        if start == self.pos {
            return Err(format!("line {line_no}: expected a key in inline table"));
        }
        Ok(self.s[start..self.pos].to_string())
    }

    fn parse_inline_table(&mut self, line_no: usize) -> Result<Value, String> {
        self.bump(line_no)?; // '{'
        let mut map = Map::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None => {
                    return Err(format!("line {line_no}: unterminated inline table"));
                }
                Some('}') => {
                    self.bump(line_no)?;
                    break;
                }
                _ => {}
            }
            let key = self.parse_key_token(line_no)?;
            self.skip_ws();
            if self.peek() != Some('=') {
                return Err(format!(
                    "line {line_no}: expected `=` after key `{key}` in inline table"
                ));
            }
            self.bump(line_no)?;
            let value = self.parse_value(line_no)?;
            if map.contains_key(&key) {
                return Err(format!(
                    "line {line_no}: duplicate key `{key}` in inline table"
                ));
            }
            map.insert(key, value);
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.bump(line_no)?;
                }
                Some('}') => {
                    self.bump(line_no)?;
                    break;
                }
                _ => {
                    return Err(format!(
                        "line {line_no}: expected `,` or `}}` in inline table"
                    ));
                }
            }
        }
        Ok(Value::Object(map))
    }

    fn parse_array(&mut self, line_no: usize) -> Result<Value, String> {
        self.bump(line_no)?; // '['
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None => return Err(format!("line {line_no}: unterminated array")),
                Some(']') => {
                    self.bump(line_no)?;
                    break;
                }
                _ => {}
            }
            items.push(self.parse_value(line_no)?);
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.bump(line_no)?;
                }
                Some(']') => {
                    self.bump(line_no)?;
                    break;
                }
                _ => return Err(format!("line {line_no}: expected `,` or `]` in array")),
            }
        }
        Ok(Value::Array(items))
    }

    fn parse_scalar(&mut self, line_no: usize) -> Result<Value, String> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if matches!(c, ',' | '}' | ']' | ' ' | '\t') {
                break;
            }
            self.pos += c.len_utf8();
        }
        let token = &self.s[start..self.pos];
        if token.is_empty() {
            return Err(format!("line {line_no}: missing value"));
        }
        match token {
            "true" => return Ok(Value::Bool(true)),
            "false" => return Ok(Value::Bool(false)),
            _ => {}
        }
        let lower = token.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "nan" | "+nan" | "-nan" | "inf" | "+inf" | "-inf" | "infinity" | "+infinity" | "-infinity"
        ) {
            return Err(format!(
                "line {line_no}: `{token}` is not representable in JSON"
            ));
        }
        if token.contains('.') || token.contains('e') || token.contains('E') {
            let number: f64 = token
                .parse()
                .map_err(|_| format!("line {line_no}: invalid number `{token}`"))?;
            if !number.is_finite() {
                return Err(format!("line {line_no}: number `{token}` is out of range"));
            }
            let json_number = serde_json::Number::from_f64(number)
                .ok_or_else(|| format!("line {line_no}: invalid number `{token}`"))?;
            return Ok(Value::Number(json_number));
        }
        if let Ok(i) = token.parse::<i64>() {
            return Ok(Value::from(i));
        }
        if let Ok(u) = token.parse::<u64>() {
            return Ok(Value::from(u));
        }
        Err(format!(
            "line {line_no}: invalid value `{token}` (expected a quoted string, number, boolean, array, or inline table)"
        ))
    }
}

/// Escape a string for use inside a double-quoted TOML value gish can parse.
pub fn escape_toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}
