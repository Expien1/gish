//! OpenAI-compatible Chat Completions request/response handling (DeepSeek primary).

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::provider::{ChatRequest, ChatResponse, Provider, ProviderError};
use crate::tools::shell_tool_schema;
#[cfg(test)]
use crate::tools::parse_shell_args;
use crate::types::{ToolCall, Usage};
#[cfg(test)]
use crate::types::Message;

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
    body.insert("stream".into(), Value::Bool(false));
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

impl Provider for OpenAiCompat {
    fn chat(&self, request: &ChatRequest<'_>) -> Result<ChatResponse, ProviderError> {
        let prepared = self.prepare(request);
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
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|e| ProviderError::Transport(e.to_string()))?;

        if !(200..300).contains(&status) {
            return Err(ProviderError::Http { status, body: text });
        }
        parse_response(&text)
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
        };
        let body = build_request_body(&req);
        assert_eq!(body["thinking"], json!({"type": "enabled", "clear_thinking": false}));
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
        };
        let mut headers = BTreeMap::new();
        headers.insert("X-Custom".to_string(), "v".to_string());
        let provider = OpenAiCompat::new("https://example.test/api/v4/", "sk-test")
            .with_headers(headers);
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
        let fn_keys: Vec<_> = value["function"].as_object().unwrap().keys().cloned().collect();
        assert_eq!(fn_keys, vec!["arguments", "name"]);
    }

    #[test]
    fn chat_endpoint_handles_override_trailing_slashes_and_query() {
        assert_eq!(chat_endpoint("https://x/api", None), "https://x/api/chat/completions");
        assert_eq!(chat_endpoint("https://x/api/", None), "https://x/api/chat/completions");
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
        };
        let provider = OpenAiCompat::new("https://ignored/api", "sk")
            .with_endpoint(Some("https://custom.example/v2/chat/completions".into()));
        let prepared = provider.prepare(&req);
        assert_eq!(prepared.url, "https://custom.example/v2/chat/completions");
    }
}
