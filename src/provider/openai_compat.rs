//! OpenAI-compatible Chat Completions request/response handling (DeepSeek primary).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::provider::{ChatRequest, ChatResponse, Provider, ProviderError};
use crate::types::{Message, ToolCall, Usage};

/// Global HTTP timeout for one chat request (covers long reasoning turns).
const HTTP_TIMEOUT_S: u64 = 600;

/// Build the `shell` tool schema. The tool definition is generated in code
/// (never read from JSONL) so the model cannot widen its own capabilities;
/// `shell_info` adds the resolved shell path/family to the description.
pub fn shell_tool_schema(shell_info: &str) -> Value {
    let mut description = String::from(
        "Execute one shell command locally. Returns exit_code, stdout, stderr (merged). Working directory inherits gish's cwd. stdin is closed.",
    );
    if !shell_info.trim().is_empty() {
        description.push('\n');
        description.push_str(shell_info);
    }
    json!({
        "type": "function",
        "function": {
            "name": "shell",
            "description": description,
            "parameters": {
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "Shell command to execute"},
                    "timeout_s": {
                        "type": "number",
                        "description": "Optional timeout in seconds (not milliseconds). Defaults to 600; max 3600."
                    }
                },
                "required": ["command"]
            }
        }
    })
}

/// Arguments of the `shell` tool after parsing the model's JSON string.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellArgs {
    /// Command passed to the shell.
    pub command: String,
    /// Optional timeout in seconds.
    pub timeout_s: Option<f64>,
}

/// Parse `function.arguments` (a JSON string) into [`ShellArgs`].
///
/// Fails if the string is not a JSON object, lacks a string `command`, or has a
/// non-numeric `timeout_s`.
pub fn parse_shell_args(arguments: &str) -> Result<ShellArgs, String> {
    let value: Value =
        serde_json::from_str(arguments).map_err(|e| format!("invalid JSON arguments: {e}"))?;
    let obj = value
        .as_object()
        .ok_or_else(|| "tool arguments must be a JSON object".to_string())?;
    let command = obj
        .get("command")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing string field `command`".to_string())?
        .to_string();
    let timeout_s = match obj.get("timeout_s") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_f64()
                .ok_or_else(|| "field `timeout_s` must be a number".to_string())?,
        ),
    };
    Ok(ShellArgs { command, timeout_s })
}

#[derive(Serialize)]
struct RequestBody<'a> {
    model: &'a str,
    messages: &'a [Message],
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<&'static str>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
}

/// Build the JSON request body for `/chat/completions`.
///
/// Deliberately omits `temperature`, `presence_penalty`, `frequency_penalty`,
/// and `thinking`: they are ignored or out of scope in thinking mode.
pub fn build_request_body(request: &ChatRequest<'_>) -> Value {
    let body = RequestBody {
        model: request.model,
        messages: request.messages,
        tools: request
            .include_tools
            .then(|| vec![shell_tool_schema(request.shell_info)]),
        tool_choice: request.include_tools.then_some("auto"),
        stream: false,
        reasoning_effort: request.reasoning_effort,
        max_tokens: request.max_tokens,
    };
    serde_json::to_value(body).expect("request body is serializable")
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
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<ToolCall>>,
}

/// Parse a chat-completions response body into a [`ChatResponse`].
///
/// The complete parsed JSON object is retained in `ChatResponse::raw`; error
/// diagnostics clip raw bodies for display while keeping the full body for
/// machine-readable JSON output.
pub fn parse_response(body: &str) -> Result<ChatResponse, ProviderError> {
    let raw: Value = serde_json::from_str(body).map_err(|e| ProviderError::Parse {
        message: e.to_string(),
        body: body.to_string(),
    })?;
    let parsed: ApiResponse =
        serde_json::from_value(raw.clone()).map_err(|e| ProviderError::Parse {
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
        raw,
    })
}

/// DeepSeek / OpenAI-compatible HTTP provider.
pub struct OpenAiCompat {
    base_url: String,
    api_key: String,
}

impl OpenAiCompat {
    /// Create a provider for `base_url` authenticating with `api_key`.
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.into(),
        }
    }

    fn endpoint(&self) -> String {
        format!("{}/chat/completions", self.base_url)
    }
}

impl Provider for OpenAiCompat {
    fn chat(&self, request: &ChatRequest<'_>) -> Result<ChatResponse, ProviderError> {
        let body = build_request_body(request);
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(HTTP_TIMEOUT_S)))
            .build()
            .new_agent();

        let mut response = agent
            .post(&self.endpoint())
            .header("Authorization", &format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .send_json(&body)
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
            reasoning_effort: None,
            include_tools: true,
            max_tokens: None,
            shell_info: "",
        }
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
        assert_eq!(resp.raw["choices"][0]["message"]["content"], "hello");
        assert_eq!(resp.raw["usage"]["prompt_cache_hit_tokens"], 7);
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
    fn invalid_arguments_degrade_to_error() {
        assert!(parse_shell_args("{not json").is_err());
        assert!(parse_shell_args("{\"timeout_s\": 5}").is_err());
        assert!(parse_shell_args("{\"command\": 123}").is_err());
        assert!(parse_shell_args("{\"command\": \"ls\", \"timeout_s\": \"soon\"}").is_err());
        assert!(parse_shell_args("[]").is_err());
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

        let mut req2 = request(&msgs);
        req2.include_tools = false;
        req2.reasoning_effort = Some("high");
        let body2 = build_request_body(&req2);
        assert!(body2.get("tools").is_none());
        assert!(body2.get("tool_choice").is_none());
        assert_eq!(body2["reasoning_effort"], "high");
        assert!(body2.get("max_tokens").is_none());

        let mut req3 = request(&msgs);
        req3.max_tokens = Some(1024);
        let body3 = build_request_body(&req3);
        assert_eq!(body3["max_tokens"], 1024);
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
}
