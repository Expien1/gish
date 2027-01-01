//! OpenAI-compatible Chat Completions request/response handling (DeepSeek primary).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::provider::sse::{self, SseAccumulator, SseLine};
use crate::provider::{ChatRequest, ChatResponse, Provider, ProviderError};
#[cfg(test)]
use crate::tools::parse_shell_args;
use crate::tools::shell_tool_schema;
#[cfg(test)]
use crate::types::Message;
use crate::types::{ToolCall, Usage};

/// Global HTTP timeout for one chat request (covers long reasoning turns).
const HTTP_TIMEOUT_S: u64 = 600;

/// Keys gish always computes itself; passthrough must not override them.
const GISH_OWNED_BODY_KEYS: &[&str] = &["model", "messages", "tools", "tool_choice", "stream"];

/// Resolve the chat-completions URL.
///
/// Pure function: an explicit `endpoint` wins; otherwise `{base_url}/chat/completions`
/// is built while preserving any query string on `base_url`
/// (e.g. `https://host/v1?api-version=1` -> `https://host/v1/chat/completions?api-version=1`).
pub fn chat_endpoint(base_url: &str, endpoint: Option<&str>) -> String {
    if let Some(explicit) = endpoint.map(str::trim).filter(|e| !e.is_empty()) {
        return explicit.to_string();
    }
    let base = base_url.trim();
    let (path, query) = match base.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (base, None),
    };
    let path = path.trim_end_matches('/');
    match query {
        Some(query) if !query.is_empty() => format!("{path}/chat/completions?{query}"),
        _ => format!("{path}/chat/completions"),
    }
}

/// A fully assembled HTTP request (endpoint, ordered headers, JSON body).
///
/// Pure data so `--print-request` and the real send path share one builder.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedRequest {
    /// Full request URL.
    pub url: String,
    /// Headers in display/send order: Authorization, Content-Type, then user headers.
    pub headers: Vec<(String, String)>,
    /// Request body JSON.
    pub body: Value,
}

/// Build the JSON request body for `/chat/completions`.
///
/// Merge order: passthrough extras first, typed fields second, gish-owned
/// fields last (typo/wrong values in extras can never override gish decisions).
pub fn build_request_body(request: &ChatRequest<'_>) -> Value {
    let mut body = Map::new();
    for (key, value) in request.body_extras {
        if GISH_OWNED_BODY_KEYS.contains(&key.as_str()) {
            continue;
        }
        body.insert(key.clone(), value.clone());
    }
    body.insert("model".into(), Value::String(request.model.to_string()));
    body.insert(
        "messages".into(),
        serde_json::to_value(request.messages).expect("messages are serializable"),
    );
    body.insert("stream".into(), Value::Bool(request.stream));
    if request.enable_tools {
        body.insert(
            "tools".into(),
            json!([shell_tool_schema(request.shell_info)]),
        );
        body.insert("tool_choice".into(), json!("auto"));
    }
    Value::Object(body)
}

#[derive(Deserialize)]
struct ApiResponse {
    choices: Vec<ApiChoice>,
    #[serde(default)]
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct ApiChoice {
    message: ApiMessage,
}

#[derive(Deserialize)]
struct ApiMessage {
    /// Declared explicitly so `role` never leaks into the flattened extras map.
    #[serde(default)]
    #[allow(dead_code)]
    role: Option<String>,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<ToolCall>>,
    /// Unknown fields (e.g. Doubao `encrypted_content`) preserved verbatim.
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// Parse a chat-completions response body into a [`ChatResponse`].
///
/// Error bodies keep the full response text internally; display clips them to
/// 500 characters.
pub fn parse_response(body: &str) -> Result<ChatResponse, ProviderError> {
    let parsed: ApiResponse = serde_json::from_str(body).map_err(|e| ProviderError::Parse {
        message: e.to_string(),
        body: body.to_string(),
    })?;
    let choice = parsed
        .choices
        .into_iter()
        .next()
        .ok_or_else(|| ProviderError::Parse {
            message: "`choices` is empty".into(),
            body: body.to_string(),
        })?;
    let msg = choice.message;
    Ok(ChatResponse {
        content: msg.content,
        reasoning_content: msg.reasoning_content,
        tool_calls: msg.tool_calls.unwrap_or_default(),
        usage: parsed.usage,
        extra: msg.extra,
    })
}

/// DeepSeek / OpenAI-compatible HTTP provider.
pub struct OpenAiCompat {
    base_url: String,
    endpoint_override: Option<String>,
    api_key: String,
    headers: BTreeMap<String, String>,
}

impl OpenAiCompat {
    /// Create a provider for `base_url` authenticating with `api_key`.
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            endpoint_override: None,
            api_key: api_key.into(),
            headers: BTreeMap::new(),
        }
    }

    /// Attach extra user headers (gish-managed names must already be filtered out).
    pub fn with_headers(mut self, headers: BTreeMap<String, String>) -> Self {
        self.headers = headers;
        self
    }

    /// Override the full chat-completions endpoint URL (wins over `base_url`).
    pub fn with_endpoint(mut self, endpoint: Option<String>) -> Self {
        self.endpoint_override = endpoint;
        self
    }

    fn endpoint(&self) -> String {
        chat_endpoint(&self.base_url, self.endpoint_override.as_deref())
    }

    /// Assemble the exact request that [`Provider::chat`] would send.
    pub fn prepare(&self, request: &ChatRequest<'_>) -> PreparedRequest {
        let mut headers = Vec::with_capacity(2 + self.headers.len());
        headers.push((
            "Authorization".to_string(),
            format!("Bearer {}", self.api_key),
        ));
        headers.push(("Content-Type".to_string(), "application/json".to_string()));
        for (name, value) in &self.headers {
            headers.push((name.clone(), value.clone()));
        }
        PreparedRequest {
            url: self.endpoint(),
            headers,
            body: build_request_body(request),
        }
    }
}

impl OpenAiCompat {
    fn send_prepared(
        &self,
        prepared: &PreparedRequest,
    ) -> Result<ureq::http::Response<ureq::Body>, ProviderError> {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(HTTP_TIMEOUT_S)))
            .build()
            .new_agent();
        let mut builder = agent.post(&prepared.url);
        for (name, value) in &prepared.headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        let mut response = builder
            .send_json(&prepared.body)
            .map_err(|e| ProviderError::Transport(e.to_string()))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let text = response
                .body_mut()
                .read_to_string()
                .map_err(|e| ProviderError::Transport(e.to_string()))?;
            return Err(ProviderError::Http { status, body: text });
        }
        Ok(response)
    }
}

fn process_stream_payload(
    payload: &str,
    accumulator: &mut SseAccumulator,
    on_delta: &mut dyn FnMut(&sse::Delta),
) -> Result<(), ProviderError> {
    let deltas = sse::parse_chunk(payload).map_err(|message| ProviderError::Parse {
        message,
        body: payload.to_string(),
    })?;
    for delta in &deltas {
        accumulator.apply(delta);
        on_delta(delta);
    }
    Ok(())
}

impl Provider for OpenAiCompat {
    fn chat(&self, request: &ChatRequest<'_>) -> Result<ChatResponse, ProviderError> {
        // Non-streaming callers always send `stream: false`.
        let plain = ChatRequest {
            stream: false,
            ..request.clone()
        };
        let prepared = self.prepare(&plain);
        let mut response = self.send_prepared(&prepared)?;
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|e| ProviderError::Transport(e.to_string()))?;
        parse_response(&text)
    }

    fn chat_stream(
        &self,
        request: &ChatRequest<'_>,
        on_delta: &mut dyn FnMut(&sse::Delta),
    ) -> Result<ChatResponse, ProviderError> {
        let streaming = ChatRequest {
            stream: true,
            ..request.clone()
        };
        let prepared = self.prepare(&streaming);
        let mut response = self.send_prepared(&prepared)?;

        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        // Some providers ignore `stream` and answer with a plain JSON body.
        if content_type.contains("application/json") {
            let text = response
                .body_mut()
                .read_to_string()
                .map_err(|e| ProviderError::Transport(e.to_string()))?;
            return parse_response(&text);
        }

        let mut reader = BufReader::new(response.body_mut().as_reader());
        let mut accumulator = SseAccumulator::new();
        let mut data_lines: Vec<String> = Vec::new();
        let mut line = String::new();
        loop {
            line.clear();
            let read = reader
                .read_line(&mut line)
                .map_err(|e| ProviderError::Transport(e.to_string()))?;
            if read == 0 {
                break;
            }
            match sse::parse_sse_line(&line) {
                SseLine::Data(data) => data_lines.push(data),
                SseLine::Blank => {
                    if !data_lines.is_empty() {
                        let payload = data_lines.join("\n");
                        data_lines.clear();
                        process_stream_payload(&payload, &mut accumulator, on_delta)?;
                    }
                }
                SseLine::Done => {
                    if !data_lines.is_empty() {
                        let payload = data_lines.join("\n");
                        data_lines.clear();
                        process_stream_payload(&payload, &mut accumulator, on_delta)?;
                    }
                    break;
                }
                SseLine::Ignored => {}
            }
        }
        if !data_lines.is_empty() {
            let payload = data_lines.join("\n");
            process_stream_payload(&payload, &mut accumulator, on_delta)?;
        }
        Ok(accumulator.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(messages: &[Message]) -> ChatRequest<'_> {
        ChatRequest {
            model: "deepseek-flash",
            messages,
            enable_tools: true,
            shell_info: "",
            body_extras: empty_extras(),
            stream: false,
        }
    }

    fn empty_extras() -> &'static Map<String, Value> {
        use std::sync::LazyLock;
        static EMPTY: LazyLock<Map<String, Value>> = LazyLock::new(Map::new);
        &EMPTY
    }

    #[test]
    fn text_response_fixture() {
        let body = r#"{
            "choices": [{"message": {"role": "assistant", "content": "hello", "reasoning_content": "thought"}}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 2, "prompt_cache_hit_tokens": 7, "prompt_cache_miss_tokens": 3}
        }"#;
        let resp = parse_response(body).unwrap();
        assert_eq!(resp.content.as_deref(), Some("hello"));
        assert_eq!(resp.reasoning_content.as_deref(), Some("thought"));
        assert!(resp.tool_calls.is_empty());
        let usage = resp.usage.unwrap();
        assert_eq!(usage.cache_hit_tokens(), Some(7));
        assert_eq!(usage.cache_miss_tokens(), Some(3));
    }

    #[test]
    fn tool_call_response_fixture() {
        let body = r#"{
            "choices": [{"message": {
                "role": "assistant",
                "content": null,
                "reasoning_content": "need ls",
                "tool_calls": [{"id": "call_1", "type": "function", "function": {"name": "shell", "arguments": "{\"command\": \"ls\", \"timeout_s\": 5}"}}]
            }}],
            "usage": {"prompt_tokens": 20, "completion_tokens": 5}
        }"#;
        let resp = parse_response(body).unwrap();
        assert_eq!(resp.content, None);
        assert_eq!(resp.reasoning_content.as_deref(), Some("need ls"));
        assert_eq!(resp.tool_calls.len(), 1);
        let args = parse_shell_args(&resp.tool_calls[0].function.arguments).unwrap();
        assert_eq!(args.command, "ls");
        assert_eq!(args.timeout_s, Some(5.0));
    }

    #[test]
    fn parallel_tool_calls_are_all_parsed_but_first_is_selected() {
        let body = r#"{
            "choices": [{"message": {
                "role": "assistant", "content": null,
                "tool_calls": [
                    {"id": "call_1", "type": "function", "function": {"name": "shell", "arguments": "{\"command\":\"ls\"}"}},
                    {"id": "call_2", "type": "function", "function": {"name": "shell", "arguments": "{\"command\":\"pwd\"}"}}
                ]
            }}]
        }"#;
        let resp = parse_response(body).unwrap();
        assert_eq!(resp.tool_calls.len(), 2);
        assert!(
            resp.tool_calls.len() > 1,
            "loop warns and executes only the first"
        );
        assert_eq!(resp.tool_calls[0].id, "call_1");
    }

    #[test]
    fn openai_nested_cache_fields_supported() {
        let usage: Usage = serde_json::from_str(
            r#"{"prompt_tokens": 100, "prompt_tokens_details": {"cached_tokens": 40}}"#,
        )
        .unwrap();
        assert_eq!(usage.cache_hit_tokens(), Some(40));
        assert_eq!(usage.cache_miss_tokens(), Some(60));
    }

    #[test]
    fn malformed_response_is_parse_error_with_raw_clip() {
        let err = parse_response("not json").unwrap_err();
        match err {
            ProviderError::Parse { body, .. } => assert_eq!(body, "not json"),
            other => panic!("unexpected error: {other:?}"),
        }
        let err = parse_response(r#"{"choices": []}"#).unwrap_err();
        assert!(matches!(err, ProviderError::Parse { .. }));
    }

    #[test]
    fn request_body_shape() {
        let msgs = vec![Message::system("s"), Message::user("hi")];
        let body = build_request_body(&request(&msgs));
        assert_eq!(body["model"], "deepseek-flash");
        assert_eq!(body["stream"], false);
        assert_eq!(body["tool_choice"], "auto");
        assert_eq!(body["tools"][0]["function"]["name"], "shell");
        assert_eq!(
            body["tools"][0]["function"]["parameters"]["required"][0],
            "command"
        );
        let desc = body["tools"][0]["function"]["description"]
            .as_str()
            .unwrap();
        assert!(desc.contains("Execute one shell command locally"));
        assert!(!desc.contains("Current shell:"));

        let mut req_with_shell = request(&msgs);
        req_with_shell.shell_info = "Current shell: /bin/bash (bash).";
        let body_with_shell = build_request_body(&req_with_shell);
        let desc2 = body_with_shell["tools"][0]["function"]["description"]
            .as_str()
            .unwrap();
        assert!(desc2.contains("Current shell: /bin/bash (bash)."));
        assert!(body.get("reasoning_effort").is_none());
        assert!(body.get("temperature").is_none());
        assert!(body.get("presence_penalty").is_none());
        assert!(body.get("frequency_penalty").is_none());
        assert!(body.get("thinking").is_none());

        let mut req_no_tools = request(&msgs);
        req_no_tools.enable_tools = false;
        let body_no_tools = build_request_body(&req_no_tools);
        assert!(body_no_tools.get("tools").is_none());
        assert!(body_no_tools.get("tool_choice").is_none());
    }

    #[test]
    fn reasoning_content_roundtrips_in_messages() {
        let msgs = vec![
            Message::system("s"),
            Message::assistant(Some("ok".into()), Some("why".into()), None),
        ];
        let body = build_request_body(&request(&msgs));
        assert_eq!(body["messages"][1]["reasoning_content"], "why");
        assert_eq!(body["messages"][1]["content"], "ok");
    }

    #[test]
    fn passthrough_extras_merge_and_cannot_override_gish_fields() {
        let msgs = vec![Message::system("s"), Message::user("hi")];
        let mut extras = Map::new();
        extras.insert(
            "thinking".into(),
            json!({"type": "enabled", "clear_thinking": false}),
        );
        extras.insert("enable_thinking".into(), json!(true));
        extras.insert("temperature".into(), json!(0.7));
        extras.insert("stop".into(), json!(["###", "END"]));
        extras.insert("stream".into(), json!(true));
        extras.insert("model".into(), json!("hijack"));
        extras.insert("tools".into(), json!([{"type": "function"}]));
        extras.insert("messages".into(), json!([]));
        extras.insert("reasoning_effort".into(), json!("high"));
        extras.insert("max_tokens".into(), json!(1024));
        let req = ChatRequest {
            model: "deepseek-flash",
            messages: &msgs,
            enable_tools: true,
            shell_info: "",
            body_extras: &extras,
            stream: false,
        };
        let body = build_request_body(&req);
        assert_eq!(
            body["thinking"],
            json!({"type": "enabled", "clear_thinking": false})
        );
        assert_eq!(body["enable_thinking"], json!(true));
        assert_eq!(body["temperature"], json!(0.7));
        assert_eq!(body["stop"], json!(["###", "END"]));
        // gish-owned fields always win.
        assert_eq!(body["stream"], json!(false));
        assert_eq!(body["model"], json!("deepseek-flash"));
        // reasoning_effort/max_tokens are ordinary passthrough fields now.
        assert_eq!(body["reasoning_effort"], json!("high"));
        assert_eq!(body["max_tokens"], json!(1024));
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["tools"][0]["function"]["name"], json!("shell"));
        assert_eq!(body["tool_choice"], json!("auto"));

        // tools disabled: extras cannot reintroduce tools/tool_choice.
        let mut extras_no_tools = Map::new();
        extras_no_tools.insert("tools".into(), json!([]));
        extras_no_tools.insert("tool_choice".into(), json!("none"));
        extras_no_tools.insert("thinking".into(), json!({"type": "disabled"}));
        let req = ChatRequest {
            model: "m",
            messages: &msgs,
            enable_tools: false,
            shell_info: "",
            body_extras: &extras_no_tools,
            stream: false,
        };
        let body = build_request_body(&req);
        assert!(body.get("tools").is_none());
        assert!(body.get("tool_choice").is_none());
        assert_eq!(body["thinking"], json!({"type": "disabled"}));
    }

    #[test]
    fn response_extra_fields_are_preserved_and_replayed() {
        let body = r#"{
            "choices": [{"message": {
                "role": "assistant",
                "content": "hello",
                "reasoning_content": "why",
                "encrypted_content": "enc-blob"
            }}],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1}
        }"#;
        let resp = parse_response(body).unwrap();
        assert_eq!(resp.extra["encrypted_content"], json!("enc-blob"));
        assert!(!resp.extra.contains_key("role"));
        assert!(!resp.extra.contains_key("content"));

        let mut msg = Message::assistant(Some("hello".into()), Some("why".into()), None);
        msg.extra = resp.extra;
        let value = serde_json::to_value(&msg).unwrap();
        let obj = value.as_object().unwrap();
        assert_eq!(obj["encrypted_content"], json!("enc-blob"));
        // `role` must appear exactly once (no flattened duplicate).
        assert_eq!(obj["role"], json!("assistant"));
        let line = serde_json::to_string(&msg).unwrap();
        assert_eq!(line.matches("\"role\"").count(), 1, "{line}");

        // Empty extra leaves serialization unchanged.
        let plain = Message::assistant(Some("x".into()), None, None);
        let value = serde_json::to_value(&plain).unwrap();
        let keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, vec!["content", "role"]);
    }

    #[test]
    fn prepare_builds_endpoint_headers_and_masks_nothing_but_orders() {
        let msgs = vec![Message::system("s")];
        let mut extras = Map::new();
        extras.insert("thinking".into(), json!({"type": "enabled"}));
        let req = ChatRequest {
            model: "m",
            messages: &msgs,
            enable_tools: false,
            shell_info: "",
            body_extras: &extras,
            stream: false,
        };
        let mut headers = BTreeMap::new();
        headers.insert("X-Custom".to_string(), "v".to_string());
        let provider =
            OpenAiCompat::new("https://example.test/api/v4/", "sk-test").with_headers(headers);
        let prepared = provider.prepare(&req);
        assert_eq!(prepared.url, "https://example.test/api/v4/chat/completions");
        assert_eq!(
            prepared.headers,
            vec![
                ("Authorization".to_string(), "Bearer sk-test".to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
                ("X-Custom".to_string(), "v".to_string()),
            ]
        );
        assert_eq!(prepared.body["model"], json!("m"));
        assert_eq!(prepared.body["thinking"], json!({"type": "enabled"}));
    }

    #[test]
    fn tool_call_extra_fields_are_preserved_and_replayed() {
        let body = r#"{
            "choices": [{"message": {
                "role": "assistant",
                "content": null,
                "reasoning_content": "call it",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "vendor_flag": {"a": 1},
                    "function": {
                        "name": "shell",
                        "arguments": "{\"command\":\"ls\"}",
                        "strict": true
                    }
                }]
            }}]
        }"#;
        let resp = parse_response(body).unwrap();
        let call = &resp.tool_calls[0];
        assert_eq!(call.extra["vendor_flag"], json!({"a": 1}));
        assert_eq!(call.function.extra["strict"], json!(true));
        assert_eq!(call.function.name, "shell");
        let args = parse_shell_args(&call.function.arguments).unwrap();
        assert_eq!(args.command, "ls");

        let mut msg = Message::assistant(None, None, Some(vec![call.clone()]));
        msg.extra = resp.extra;
        let value = serde_json::to_value(&msg).unwrap();
        let tc = &value["tool_calls"][0];
        assert_eq!(tc["vendor_flag"], json!({"a": 1}));
        assert_eq!(tc["function"]["strict"], json!(true));
        assert_eq!(tc["id"], json!("call_1"));

        // Empty extras serialize without extra keys.
        let plain = ToolCall {
            id: "c".into(),
            kind: "function".into(),
            function: crate::types::FunctionCall {
                name: "shell".into(),
                arguments: "{}".into(),
                extra: Map::new(),
            },
            extra: Map::new(),
        };
        let value = serde_json::to_value(&plain).unwrap();
        let tc_keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        assert_eq!(tc_keys, vec!["function", "id", "type"]);
        let fn_keys: Vec<_> = value["function"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(fn_keys, vec!["arguments", "name"]);
    }

    #[test]
    fn chat_endpoint_handles_override_trailing_slashes_and_query() {
        assert_eq!(
            chat_endpoint("https://x/api", None),
            "https://x/api/chat/completions"
        );
        assert_eq!(
            chat_endpoint("https://x/api/", None),
            "https://x/api/chat/completions"
        );
        assert_eq!(
            chat_endpoint("https://x/v1?api-version=2024-01&x=1", None),
            "https://x/v1/chat/completions?api-version=2024-01&x=1"
        );
        assert_eq!(
            chat_endpoint("https://x/v1/?api-version=1", None),
            "https://x/v1/chat/completions?api-version=1"
        );
        // Explicit endpoint wins over base_url and query handling.
        assert_eq!(
            chat_endpoint("https://x/api", Some("https://y/custom/chat")),
            "https://y/custom/chat"
        );
        // Blank endpoint behaves as unset.
        assert_eq!(
            chat_endpoint("https://x/api", Some("  ")),
            "https://x/api/chat/completions"
        );
    }

    #[test]
    fn prepare_uses_endpoint_override() {
        let msgs = vec![Message::system("s")];
        let req = ChatRequest {
            model: "m",
            messages: &msgs,
            enable_tools: false,
            shell_info: "",
            body_extras: empty_extras(),
            stream: false,
        };
        let provider = OpenAiCompat::new("https://ignored/api", "sk")
            .with_endpoint(Some("https://custom.example/v2/chat/completions".into()));
        let prepared = provider.prepare(&req);
        assert_eq!(prepared.url, "https://custom.example/v2/chat/completions");
    }

    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// One-shot local HTTP server capturing the request JSON body.
    fn spawn_http_server(
        status: u16,
        content_type: &'static str,
        body: &'static str,
    ) -> (String, Arc<Mutex<Option<Value>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(None));
        let capture = captured.clone();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let header_end = loop {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
                let content_length: usize = head
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                while buf.len() < header_end + content_length {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                if let Ok(value) =
                    serde_json::from_slice(&buf[header_end..header_end + content_length])
                {
                    *capture.lock().unwrap() = Some(value);
                }
                let reason = if status == 200 { "OK" } else { "Error" };
                let response = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{addr}"), captured)
    }

    #[test]
    fn build_request_body_uses_request_stream_flag() {
        let msgs = vec![Message::system("s")];
        let mut req = request(&msgs);
        assert_eq!(build_request_body(&req)["stream"], json!(false));
        req.stream = true;
        assert_eq!(build_request_body(&req)["stream"], json!(true));
        // Passthrough extras still cannot override `stream`.
        let mut extras = Map::new();
        extras.insert("stream".into(), json!(false));
        let req = ChatRequest {
            model: "m",
            messages: &msgs,
            enable_tools: false,
            shell_info: "",
            body_extras: &extras,
            stream: true,
        };
        assert_eq!(build_request_body(&req)["stream"], json!(true));
    }

    #[test]
    fn chat_stream_parses_text_and_reasoning() {
        let sse = "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"reasoning_content\":\"thi\"}}]}\n\n\
: ping\n\n\
data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"nk\",\"content\":\"he\"}}]}\n\n\
data: {\"choices\":[{\"delta\":{\"content\":\"llo\"},\"finish_reason\":\"stop\"}]}\n\n\
data: [DONE]\n\n";
        let (base, captured) = spawn_http_server(200, "text/event-stream", sse);
        let msgs = vec![Message::system("s"), Message::user("hi")];
        let req = request(&msgs);
        let provider = OpenAiCompat::new(base, "sk-test");
        let mut deltas = Vec::new();
        let resp = provider
            .chat_stream(&req, &mut |d| deltas.push(d.clone()))
            .unwrap();
        assert_eq!(resp.content.as_deref(), Some("hello"));
        assert_eq!(resp.reasoning_content.as_deref(), Some("think"));
        assert!(resp.tool_calls.is_empty());
        assert!(!resp.extra.contains_key("role"));
        assert!(
            deltas
                .iter()
                .any(|d| matches!(d, sse::Delta::Content(t) if t == "he"))
        );
        assert!(
            deltas
                .iter()
                .any(|d| matches!(d, sse::Delta::Reasoning(t) if t == "thi"))
        );
        let body = captured.lock().unwrap().clone().expect("captured body");
        assert_eq!(body["stream"], json!(true));
    }

    #[test]
    fn chat_stream_aggregates_fragmented_tool_calls() {
        let sse = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"shell\",\"arguments\":\"{\\\"comm\"}}]}}]}\n\n\
data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"and\\\":\\\"ls\\\"}\"}}]}}]}\n\n\
data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n\
data: [DONE]\n\n";
        let (base, _captured) = spawn_http_server(200, "text/event-stream", sse);
        let msgs = vec![Message::system("s"), Message::user("hi")];
        let req = request(&msgs);
        let provider = OpenAiCompat::new(base, "sk-test");
        let resp = provider.chat_stream(&req, &mut |_| {}).unwrap();
        assert_eq!(resp.tool_calls.len(), 1);
        let call = &resp.tool_calls[0];
        assert_eq!(call.id, "call_1");
        assert_eq!(call.function.name, "shell");
        let args = parse_shell_args(&call.function.arguments).unwrap();
        assert_eq!(args.command, "ls");
    }

    #[test]
    fn chat_stream_falls_back_on_plain_json_response() {
        let (base, captured) = spawn_http_server(
            200,
            "application/json",
            r#"{"choices":[{"message":{"role":"assistant","content":"plain"}}]}"#,
        );
        let msgs = vec![Message::system("s")];
        let req = request(&msgs);
        let provider = OpenAiCompat::new(base, "sk-test");
        let mut called = false;
        let resp = provider.chat_stream(&req, &mut |_| called = true).unwrap();
        assert_eq!(resp.content.as_deref(), Some("plain"));
        assert!(!called, "no deltas on JSON fallback");
        assert_eq!(
            captured.lock().unwrap().as_ref().unwrap()["stream"],
            json!(true)
        );
    }

    #[test]
    fn chat_stream_maps_http_and_mid_stream_errors() {
        let msgs = vec![Message::system("s")];
        let req = request(&msgs);

        // Non-2xx becomes ProviderError::Http.
        let (base, _) = spawn_http_server(500, "application/json", "{\"error\":\"boom\"}");
        let provider = OpenAiCompat::new(base, "sk-test");
        match provider.chat_stream(&req, &mut |_| {}).unwrap_err() {
            ProviderError::Http { status, .. } => assert_eq!(status, 500),
            other => panic!("unexpected error: {other:?}"),
        }

        // Mid-stream error chunk becomes ProviderError::Parse.
        let (base, _) = spawn_http_server(
            200,
            "text/event-stream",
            "data: {\"error\":{\"message\":\"rate limited\"}}\n\n",
        );
        let provider = OpenAiCompat::new(base, "sk-test");
        match provider.chat_stream(&req, &mut |_| {}).unwrap_err() {
            ProviderError::Parse { message, .. } => {
                assert!(message.contains("stream error: rate limited"), "{message}");
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn chat_non_streaming_forces_stream_false() {
        let (base, captured) = spawn_http_server(
            200,
            "application/json",
            r#"{"choices":[{"message":{"role":"assistant","content":"ok"}}]}"#,
        );
        let msgs = vec![Message::system("s")];
        let mut req = request(&msgs);
        req.stream = true; // must be ignored by chat()
        let provider = OpenAiCompat::new(base, "sk-test");
        let resp = provider.chat(&req).unwrap();
        assert_eq!(resp.content.as_deref(), Some("ok"));
        assert_eq!(
            captured.lock().unwrap().as_ref().unwrap()["stream"],
            json!(false)
        );
    }
}
