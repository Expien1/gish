//! Stdout output formatting for JSON mode and request previews.

use serde_json::{Map, Value};

use crate::config::ToolOutputMode;
use crate::provider::openai_compat::PreparedRequest;
use crate::style::{BOLD_CYAN, DIM, Styler};
use crate::types::{Message, Usage};

/// Effective stdout output behavior (CLI merged with `[output]` config).
#[derive(Debug, Clone, Copy)]
pub(crate) struct OutputOptions {
    /// Output JSON instead of plain text.
    pub(crate) json: bool,
    /// Tool output granularity.
    pub(crate) tools: ToolOutputMode,
    /// Include model reasoning in output.
    pub(crate) thinking: bool,
    /// Resolved ANSI styling for stdout/stderr.
    pub(crate) style: Styler,
}

/// Data collected for JSON output: model-generated messages of this run and
/// aggregated token usage across turns.
#[derive(Debug, Default)]
pub(crate) struct JsonCollector {
    /// New model-generated messages (assistant/tool) in OpenAI format.
    pub(crate) messages: Vec<Message>,
    /// Sum of `prompt_tokens` over turns that reported usage.
    pub(crate) prompt_tokens: Option<u64>,
    /// Sum of `completion_tokens` over turns that reported usage.
    pub(crate) completion_tokens: Option<u64>,
    /// Sum of `prompt_cache_hit_tokens` over turns that reported it.
    pub(crate) cache_hit_tokens: Option<u64>,
    /// Sum of `prompt_cache_miss_tokens` over turns that reported it.
    pub(crate) cache_miss_tokens: Option<u64>,
}

impl JsonCollector {
    fn add_usage(&mut self, usage: &Usage) {
        add_opt(&mut self.prompt_tokens, usage.prompt_tokens);
        add_opt(&mut self.completion_tokens, usage.completion_tokens);
        add_opt(&mut self.cache_hit_tokens, usage.cache_hit_tokens());
        add_opt(&mut self.cache_miss_tokens, usage.cache_miss_tokens());
    }
}

fn add_opt(slot: &mut Option<u64>, value: Option<u64>) {
    if let Some(v) = value {
        *slot = Some(slot.unwrap_or(0).saturating_add(v));
    }
}

/// Per-run output sink: plain-text printing plus optional JSON collection.
///
/// The agent loop only reports events; formatting decisions live here so
/// streaming (per-delta events) can reuse the same sink.
pub(crate) struct RunOutput<'a> {
    options: OutputOptions,
    collector: Option<&'a mut JsonCollector>,
}

impl<'a> RunOutput<'a> {
    pub(crate) fn new(options: OutputOptions, collector: Option<&'a mut JsonCollector>) -> Self {
        Self { options, collector }
    }

    pub(crate) fn thinking(&self) -> bool {
        self.options.thinking
    }

    pub(crate) fn tools(&self) -> ToolOutputMode {
        self.options.tools
    }

    pub(crate) fn style(&self) -> &Styler {
        &self.options.style
    }

    /// Emit model reasoning in plain-text mode when `--show-thinking` is on.
    pub(crate) fn reasoning(&self, text: &str) {
        if !self.options.json && self.options.thinking {
            emit_stdout(&self.options.style, Some(DIM), text);
        }
    }

    /// Emit the tool command (or raw arguments on parse failure).
    pub(crate) fn tool_call(&self, text: &str) {
        if !self.options.json && self.options.tools != ToolOutputMode::Off {
            emit_stdout(&self.options.style, Some(BOLD_CYAN), text);
        }
    }

    /// Emit the model-visible tool result.
    pub(crate) fn tool_result(&self, text: &str) {
        if !self.options.json && self.options.tools == ToolOutputMode::All {
            emit_stdout(&self.options.style, Some(DIM), text);
        }
    }

    /// Accumulate turn usage into the JSON collector (no-op in text mode).
    pub(crate) fn usage(&mut self, usage: &Usage) {
        if let Some(collector) = self.collector.as_deref_mut() {
            collector.add_usage(usage);
        }
    }

    /// Collect one model-generated message for JSON output (no-op in text mode).
    pub(crate) fn message(&mut self, message: Message) {
        if let Some(collector) = self.collector.as_deref_mut() {
            collector.messages.push(message);
        }
    }
}

/// Print a plain-text stdout block (optionally styled) with a trailing newline.
pub(crate) fn emit_stdout(style: &Styler, code: Option<&str>, text: &str) {
    if text.is_empty() {
        return;
    }
    let rendered = match code {
        Some(code) => style.paint_stdout(code, text),
        None => text.to_string(),
    };
    print!("{rendered}");
    if !text.ends_with('\n') {
        println!();
    }
}

pub(crate) fn usage_value(c: &JsonCollector) -> Value {
    let mut map = Map::new();
    if let Some(v) = c.prompt_tokens {
        map.insert("prompt_tokens".into(), Value::from(v));
    }
    if let Some(v) = c.completion_tokens {
        map.insert("completion_tokens".into(), Value::from(v));
    }
    if let Some(v) = c.cache_hit_tokens {
        map.insert("prompt_cache_hit_tokens".into(), Value::from(v));
    }
    if let Some(v) = c.cache_miss_tokens {
        map.insert("prompt_cache_miss_tokens".into(), Value::from(v));
    }
    if map.is_empty() {
        Value::Null
    } else {
        Value::Object(map)
    }
}

pub(crate) fn print_json_output(collector: &JsonCollector, metadata: bool) {
    let mut map = Map::new();
    let messages =
        serde_json::to_value(&collector.messages).unwrap_or_else(|_| Value::Array(vec![]));
    map.insert("messages".into(), messages);
    if metadata {
        map.insert("usage".into(), usage_value(collector));
    }
    println!("{}", Value::Object(map));
}


/// Print a prepared request for `--print-request` (headers masked).
pub(crate) fn print_prepared_request(prepared: &PreparedRequest) {
    println!("POST {}", prepared.url);
    for (name, value) in &prepared.headers {
        println!("{name}: {}", mask_header_value(name, value));
    }
    println!();
    match serde_json::to_string_pretty(&prepared.body) {
        Ok(text) => println!("{text}"),
        Err(_) => println!("{}", prepared.body),
    }
}

/// Mask sensitive header values while keeping the auth scheme visible.
///
/// Pure function: `Authorization: Bearer sk-...` -> `Bearer ***`; other
/// sensitive-looking header names (keys, tokens, secrets, cookies) -> `***`.
pub(crate) fn mask_header_value(name: &str, value: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower == "authorization" {
        if value.ends_with("<unset>") {
            return value.to_string();
        }
        return match value.split_once(' ') {
            Some((scheme, _)) => format!("{scheme} ***"),
            None => "***".to_string(),
        };
    }
    if lower == "cookie"
        || lower.contains("key")
        || lower.contains("token")
        || lower.contains("secret")
    {
        return "***".to_string();
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_header_value_masks_sensitive_names_only() {
        assert_eq!(mask_header_value("Authorization", "Bearer sk-123"), "Bearer ***");
        assert_eq!(mask_header_value("authorization", "Bearer sk-123"), "Bearer ***");
        assert_eq!(mask_header_value("Authorization", "raw"), "***");
        assert_eq!(mask_header_value("Authorization", "Bearer <unset>"), "Bearer <unset>");
        assert_eq!(mask_header_value("x-api-key", "abc"), "***");
        assert_eq!(mask_header_value("X-Auth-Token", "abc"), "***");
        assert_eq!(mask_header_value("Cookie", "a=b"), "***");
        assert_eq!(mask_header_value("Content-Type", "application/json"), "application/json");
        assert_eq!(mask_header_value("X-Custom", "visible"), "visible");
    }
}
