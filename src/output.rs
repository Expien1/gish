//! Stdout output formatting for JSON mode and request previews.

use std::io::Write;

use serde_json::{Map, Value};

use crate::config::ToolOutputMode;
use crate::provider::openai_compat::PreparedRequest;
use crate::style::{BOLD_CYAN, DIM, FAINT_GRAY, Styler};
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
    /// Stream plain-text output incrementally (never with JSON output).
    pub(crate) stream: bool,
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
    reasoning_open: bool,
    content_started: bool,
    content_ended_with_newline: bool,
    content_streamed_this_response: bool,
}

impl<'a> RunOutput<'a> {
    pub(crate) fn new(options: OutputOptions, collector: Option<&'a mut JsonCollector>) -> Self {
        Self {
            options,
            collector,
            reasoning_open: false,
            content_started: false,
            content_ended_with_newline: false,
            content_streamed_this_response: false,
        }
    }

    /// Whether incremental (streaming) plain-text output is enabled.
    pub(crate) fn stream(&self) -> bool {
        self.options.stream
    }

    /// Whether content deltas were printed for the most recent response
    /// (used to tell whether the final answer still needs to be printed).
    pub(crate) fn content_was_streamed(&self) -> bool {
        self.content_streamed_this_response
    }

    /// Reset per-response streaming state at the start of a turn.
    pub(crate) fn begin_response(&mut self) {
        self.content_streamed_this_response = false;
    }

    /// Close an open dim reasoning block (reset style + newline).
    fn close_reasoning(&mut self) {
        if self.reasoning_open {
            print!("{}", self.options.style.stdout_reset());
            println!();
            self.reasoning_open = false;
        }
    }

    /// Stream one reasoning delta (plain text with thinking enabled only).
    pub(crate) fn reasoning_delta(&mut self, text: &str) {
        if self.options.json || !self.options.thinking || text.is_empty() {
            return;
        }
        if !self.reasoning_open {
            print!("{}", self.options.style.stdout_code(DIM));
            self.reasoning_open = true;
        }
        print!("{text}");
        let _ = std::io::stdout().flush();
    }

    /// Stream one content delta (plain text only; JSON with streaming is rejected).
    pub(crate) fn content_delta(&mut self, text: &str) {
        if self.options.json || text.is_empty() {
            return;
        }
        if self.reasoning_open {
            self.close_reasoning();
        }
        print!("{text}");
        let _ = std::io::stdout().flush();
        self.content_started = true;
        self.content_streamed_this_response = true;
        self.content_ended_with_newline = text.ends_with('\n');
    }

    /// Finish one streamed response: close styles and ensure a trailing newline.
    pub(crate) fn finish_response(&mut self) {
        if !self.options.stream {
            return;
        }
        self.close_reasoning();
        if self.content_started && !self.content_ended_with_newline {
            println!();
        }
        self.content_started = false;
        self.content_ended_with_newline = false;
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

    /// Emit model reasoning in plain-text mode when `--thinking-output` is on.
    pub(crate) fn reasoning(&self, text: &str) {
        if !self.options.json && self.options.thinking {
            emit_stdout(&self.options.style, Some(DIM), text);
        }
    }

    /// Emit the tool command (or raw arguments on parse failure).
    pub(crate) fn tool_call(&mut self, text: &str) {
        if !self.options.json && self.options.tools != ToolOutputMode::Off {
            self.close_reasoning();
            emit_stdout(&self.options.style, Some(BOLD_CYAN), text);
        }
    }

    /// Emit the model-visible tool result (faint gray, distinct from dim reasoning).
    pub(crate) fn tool_result(&mut self, text: &str) {
        if !self.options.json && self.options.tools == ToolOutputMode::All {
            self.close_reasoning();
            emit_stdout(&self.options.style, Some(FAINT_GRAY), text);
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
        assert_eq!(
            mask_header_value("Authorization", "Bearer sk-123"),
            "Bearer ***"
        );
        assert_eq!(
            mask_header_value("authorization", "Bearer sk-123"),
            "Bearer ***"
        );
        assert_eq!(mask_header_value("Authorization", "raw"), "***");
        assert_eq!(
            mask_header_value("Authorization", "Bearer <unset>"),
            "Bearer <unset>"
        );
        assert_eq!(mask_header_value("x-api-key", "abc"), "***");
        assert_eq!(mask_header_value("X-Auth-Token", "abc"), "***");
        assert_eq!(mask_header_value("Cookie", "a=b"), "***");
        assert_eq!(
            mask_header_value("Content-Type", "application/json"),
            "application/json"
        );
        assert_eq!(mask_header_value("X-Custom", "visible"), "visible");
    }
}
