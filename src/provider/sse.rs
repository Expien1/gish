//! SSE parsing and chunk accumulation for streaming Chat Completions responses.
//!
//! Pure functions/state only: no I/O, no HTTP, no printing. The transport layer
//! feeds decoded lines into [`parse_sse_line`], splits events, parses JSON
//! chunks with [`parse_chunk`], and accumulates the result with
//! [`SseAccumulator`] into the same [`ChatResponse`] shape as the non-streaming
//! path.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::provider::ChatResponse;
use crate::types::{FunctionCall, ToolCall, Usage};

/// One decoded SSE line.
#[derive(Debug, Clone, PartialEq)]
pub enum SseLine {
    /// `data: <payload>` carrying a JSON chunk (or `[DONE]` handled as [`Done`]).
    Data(String),
    /// `data: [DONE]` terminator.
    Done,
    /// Empty line: event boundary.
    Blank,
    /// Comment (`: ping`), `event:`, `id:`, `retry:` or unknown field.
    Ignored,
}

/// Parse one SSE line (without the trailing newline).
pub fn parse_sse_line(line: &str) -> SseLine {
    let line = line.trim_end_matches(['\r', '\n']);
    if line.is_empty() {
        return SseLine::Blank;
    }
    if line.starts_with(':') {
        return SseLine::Ignored;
    }
    if let Some(rest) = line.strip_prefix("data:") {
        let payload = rest.strip_prefix(' ').unwrap_or(rest);
        if payload.trim() == "[DONE]" {
            return SseLine::Done;
        }
        return SseLine::Data(payload.to_string());
    }
    SseLine::Ignored
}

/// One streaming delta extracted from a chunk.
#[derive(Debug, Clone, PartialEq)]
pub enum Delta {
    /// Text content delta.
    Content(String),
    /// Reasoning-trace delta (`reasoning_content`).
    Reasoning(String),
    /// Tool-call delta; `id`/`name` usually appear only in the first chunk and
    /// `arguments` fragments must be concatenated per `index`.
    ToolCallChunk {
        /// Chunk index identifying the tool call (defaults to array position).
        index: usize,
        /// Tool-call id, when present in this chunk.
        id: Option<String>,
        /// Tool-call type (`function`), when present.
        kind: Option<String>,
        /// Function name, when present.
        name: Option<String>,
        /// Raw JSON arguments fragment, when present.
        arguments: Option<String>,
        /// Unknown call-level fields in this chunk.
        extra: Map<String, Value>,
        /// Unknown `function`-level fields in this chunk.
        function_extra: Map<String, Value>,
    },
    /// `finish_reason` marker from the choice.
    Finish(Option<String>),
    /// Token usage reported in a chunk (e.g. final chunk).
    Usage(Usage),
    /// Unknown delta-level field preserved for verbatim replay.
    Extra(String, Value),
}

const KNOWN_CALL_KEYS: &[&str] = &["index", "id", "type", "function"];
const KNOWN_FUNCTION_KEYS: &[&str] = &["name", "arguments"];

/// Parse one JSON chunk payload into deltas.
///
/// Returns `Err` for malformed JSON, non-object payloads, or `{"error": ...}`
/// events emitted inside an HTTP 200 stream.
pub fn parse_chunk(payload: &str) -> Result<Vec<Delta>, String> {
    let value: Value =
        serde_json::from_str(payload).map_err(|e| format!("invalid stream chunk: {e}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "stream chunk must be a JSON object".to_string())?;
    if let Some(error) = object.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| error.to_string());
        return Err(format!("stream error: {message}"));
    }

    let mut deltas = Vec::new();
    if let Some(usage_value) = object.get("usage").filter(|v| !v.is_null())
        && let Ok(usage) = serde_json::from_value::<Usage>(usage_value.clone())
    {
        deltas.push(Delta::Usage(usage));
    }

    let Some(choice) = object
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
    else {
        return Ok(deltas);
    };
    if let Some(finish) = choice.get("finish_reason").and_then(Value::as_str) {
        deltas.push(Delta::Finish(Some(finish.to_string())));
    }
    let Some(delta) = choice.get("delta").and_then(Value::as_object) else {
        return Ok(deltas);
    };
    for (key, value) in delta {
        match key.as_str() {
            // Never preserve `role` in extras (it would duplicate the field on replay).
            "role" => {}
            "content" => {
                if let Some(text) = value.as_str()
                    && !text.is_empty()
                {
                    deltas.push(Delta::Content(text.to_string()));
                }
            }
            "reasoning_content" => {
                if let Some(text) = value.as_str()
                    && !text.is_empty()
                {
                    deltas.push(Delta::Reasoning(text.to_string()));
                }
            }
            "tool_calls" => {
                let Some(calls) = value.as_array() else {
                    continue;
                };
                for (position, call) in calls.iter().enumerate() {
                    let Some(call) = call.as_object() else {
                        continue;
                    };
                    let index = call
                        .get("index")
                        .and_then(Value::as_u64)
                        .map(|i| i as usize)
                        .unwrap_or(position);
                    let id = non_empty_str(call.get("id"));
                    let kind = non_empty_str(call.get("type"));
                    let function = call.get("function").and_then(Value::as_object);
                    let name = function.and_then(|f| non_empty_str(f.get("name")));
                    let arguments = function
                        .and_then(|f| f.get("arguments"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let mut extra = Map::new();
                    for (k, v) in call {
                        if !KNOWN_CALL_KEYS.contains(&k.as_str()) {
                            extra.insert(k.clone(), v.clone());
                        }
                    }
                    let mut function_extra = Map::new();
                    if let Some(function) = function {
                        for (k, v) in function {
                            if !KNOWN_FUNCTION_KEYS.contains(&k.as_str()) {
                                function_extra.insert(k.clone(), v.clone());
                            }
                        }
                    }
                    deltas.push(Delta::ToolCallChunk {
                        index,
                        id,
                        kind,
                        name,
                        arguments,
                        extra,
                        function_extra,
                    });
                }
            }
            _ => deltas.push(Delta::Extra(key.clone(), value.clone())),
        }
    }
    Ok(deltas)
}

fn non_empty_str(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Merge two values seen under the same streamed key: strings concatenate,
/// arrays extend, objects merge per key (recursively), everything else is
/// replaced by the newer value.
pub fn merge_extra_value(current: &mut Value, next: &Value) {
    match (current, next) {
        (Value::String(a), Value::String(b)) => a.push_str(b),
        (Value::Array(a), Value::Array(b)) => a.extend(b.iter().cloned()),
        (Value::Object(a), Value::Object(b)) => {
            for (key, value) in b {
                match a.get_mut(key) {
                    Some(existing) => merge_extra_value(existing, value),
                    None => {
                        a.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (slot, value) => *slot = value.clone(),
    }
}

fn merge_map(into: &mut Map<String, Value>, from: &Map<String, Value>) {
    for (key, value) in from {
        match into.get_mut(key) {
            Some(existing) => merge_extra_value(existing, value),
            None => {
                into.insert(key.clone(), value.clone());
            }
        }
    }
}

#[derive(Debug, Default)]
struct ToolCallState {
    id: Option<String>,
    kind: Option<String>,
    name: Option<String>,
    arguments: String,
    extra: Map<String, Value>,
    function_extra: Map<String, Value>,
}

/// Accumulate stream deltas into a final [`ChatResponse`].
#[derive(Debug, Default)]
pub struct SseAccumulator {
    content: Option<String>,
    reasoning: Option<String>,
    tool_calls: BTreeMap<usize, ToolCallState>,
    extra: Map<String, Value>,
    usage: Option<Usage>,
}

impl SseAccumulator {
    /// Create an empty accumulator.
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply one delta.
    pub fn apply(&mut self, delta: &Delta) {
        match delta {
            Delta::Content(text) => match &mut self.content {
                Some(content) => content.push_str(text),
                None => self.content = Some(text.clone()),
            },
            Delta::Reasoning(text) => match &mut self.reasoning {
                Some(reasoning) => reasoning.push_str(text),
                None => self.reasoning = Some(text.clone()),
            },
            Delta::ToolCallChunk {
                index,
                id,
                kind,
                name,
                arguments,
                extra,
                function_extra,
            } => {
                let state = self.tool_calls.entry(*index).or_default();
                if let Some(id) = id {
                    state.id = Some(id.clone());
                }
                if let Some(kind) = kind {
                    state.kind = Some(kind.clone());
                }
                if let Some(name) = name {
                    state.name = Some(name.clone());
                }
                if let Some(arguments) = arguments {
                    state.arguments.push_str(arguments);
                }
                merge_map(&mut state.extra, extra);
                merge_map(&mut state.function_extra, function_extra);
            }
            Delta::Finish(_) => {}
            Delta::Usage(usage) => self.usage = Some(usage.clone()),
            Delta::Extra(key, value) => match self.extra.get_mut(key) {
                Some(existing) => merge_extra_value(existing, value),
                None => {
                    self.extra.insert(key.clone(), value.clone());
                }
            },
        }
    }

    /// Finish streaming and build the same response shape as the non-stream path.
    pub fn finish(self) -> ChatResponse {
        let tool_calls = self
            .tool_calls
            .into_values()
            .map(|state| ToolCall {
                id: state.id.unwrap_or_default(),
                kind: state.kind.unwrap_or_else(|| "function".to_string()),
                function: FunctionCall {
                    name: state.name.unwrap_or_default(),
                    arguments: state.arguments,
                    extra: state.function_extra,
                },
                extra: state.extra,
            })
            .collect();
        ChatResponse {
            content: self.content,
            reasoning_content: self.reasoning,
            tool_calls,
            usage: self.usage,
            extra: self.extra,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn apply_all(acc: &mut SseAccumulator, payload: &str) {
        for delta in parse_chunk(payload).unwrap() {
            acc.apply(&delta);
        }
    }

    #[test]
    fn parse_sse_line_variants() {
        assert_eq!(
            parse_sse_line("data: {\"a\":1}\r\n"),
            SseLine::Data("{\"a\":1}".to_string())
        );
        assert_eq!(
            parse_sse_line("data:{\"a\":1}"),
            SseLine::Data("{\"a\":1}".to_string())
        );
        assert_eq!(parse_sse_line("data: [DONE]"), SseLine::Done);
        assert_eq!(parse_sse_line(""), SseLine::Blank);
        assert_eq!(parse_sse_line(": ping"), SseLine::Ignored);
        assert_eq!(parse_sse_line("event: message"), SseLine::Ignored);
        assert_eq!(parse_sse_line("id: 1"), SseLine::Ignored);
    }

    #[test]
    fn parse_chunk_rejects_errors_and_garbage() {
        assert!(parse_chunk("not json").is_err());
        assert!(parse_chunk("[]").is_err());
        let err = parse_chunk(r#"{"error":{"message":"rate limited","type":"x"}}"#).unwrap_err();
        assert!(err.contains("stream error: rate limited"), "{err}");
        // Chunk with only usage and no choices is valid.
        let deltas =
            parse_chunk(r#"{"choices":[],"usage":{"prompt_tokens":1,"completion_tokens":2}}"#)
                .unwrap();
        assert!(matches!(deltas.as_slice(), [Delta::Usage(_)]));
    }

    #[test]
    fn accumulate_text_and_reasoning_stream() {
        let mut acc = SseAccumulator::new();
        apply_all(
            &mut acc,
            r#"{"choices":[{"delta":{"role":"assistant","reasoning_content":"thin"}}]}"#,
        );
        apply_all(
            &mut acc,
            r#"{"choices":[{"delta":{"reasoning_content":"king"}}]}"#,
        );
        apply_all(&mut acc, r#"{"choices":[{"delta":{"content":"你"}}]}"#);
        apply_all(
            &mut acc,
            r#"{"choices":[{"delta":{"content":"好"},"finish_reason":"stop"}]}"#,
        );
        apply_all(
            &mut acc,
            r#"{"choices":[],"usage":{"prompt_tokens":3,"completion_tokens":4}}"#,
        );
        let resp = acc.finish();
        assert_eq!(resp.content.as_deref(), Some("你好"));
        assert_eq!(resp.reasoning_content.as_deref(), Some("thinking"));
        assert!(resp.tool_calls.is_empty());
        assert_eq!(resp.usage.unwrap().prompt_tokens, Some(3));
        assert!(!resp.extra.contains_key("role"));
        assert!(resp.extra.is_empty());
    }

    #[test]
    fn accumulate_fragmented_tool_calls_by_index() {
        let mut acc = SseAccumulator::new();
        apply_all(
            &mut acc,
            r#"{"choices":[{"delta":{"tool_calls":[
                {"index":0,"id":"call_1","type":"function","vendor":{"a":"x"},"function":{"name":"shell","arguments":"{\"comm","strict":true}},
                {"index":1,"id":"call_2","type":"function","function":{"name":"shell","arguments":"{}"}}
            ]}}]}"#,
        );
        // Continuation chunks only carry index + arguments (and may interleave).
        apply_all(
            &mut acc,
            r#"{"choices":[{"delta":{"tool_calls":[
                {"index":1,"function":{"arguments":""}},
                {"index":0,"function":{"arguments":"and\":\"ls\"}"}}
            ]}}]}"#,
        );
        let resp = acc.finish();
        assert_eq!(resp.tool_calls.len(), 2);
        let first = &resp.tool_calls[0];
        assert_eq!(first.id, "call_1");
        assert_eq!(first.kind, "function");
        assert_eq!(first.function.name, "shell");
        assert_eq!(first.function.arguments, "{\"command\":\"ls\"}");
        assert_eq!(first.extra["vendor"], json!({"a": "x"}));
        assert_eq!(first.function.extra["strict"], json!(true));
        let second = &resp.tool_calls[1];
        assert_eq!(second.id, "call_2");
        assert_eq!(second.function.arguments, "{}");
    }

    #[test]
    fn unknown_delta_fields_merge_strings_and_objects() {
        let mut acc = SseAccumulator::new();
        apply_all(
            &mut acc,
            r#"{"choices":[{"delta":{"encrypted_content":"ab","meta":{"a":"1","n":1}}}]}"#,
        );
        apply_all(
            &mut acc,
            r#"{"choices":[{"delta":{"encrypted_content":"cd","meta":{"a":"2","b":true}}}]}"#,
        );
        let resp = acc.finish();
        assert_eq!(resp.extra["encrypted_content"], json!("abcd"));
        assert_eq!(resp.extra["meta"], json!({"a": "12", "b": true, "n": 1}));
    }

    #[test]
    fn empty_content_chunks_yield_none_and_unknown_arrays_extend() {
        let mut acc = SseAccumulator::new();
        apply_all(&mut acc, r#"{"choices":[{"delta":{"content":""}}]}"#);
        apply_all(&mut acc, r#"{"choices":[{"delta":{"tags":["a"]}}]}"#);
        apply_all(
            &mut acc,
            r#"{"choices":[{"delta":{"tags":["b"],"content":null}}]}"#,
        );
        let resp = acc.finish();
        assert_eq!(resp.content, None);
        assert_eq!(resp.extra["tags"], json!(["a", "b"]));
    }
}
