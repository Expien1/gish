//! Provider abstraction: one method that sends a chat request and returns the model reply.

use crate::types::{Message, ToolCall, Usage};

pub mod openai_compat;
pub mod sse;

/// One chat-completions request.
#[derive(Debug, Clone)]
pub struct ChatRequest<'a> {
    /// Model name.
    pub model: &'a str,
    /// Full message history including the leading system message.
    pub messages: &'a [Message],
    /// Whether to advertise the hard-coded `shell` tool.
    pub enable_tools: bool,
    /// Stable shell description (executable path and family) embedded in the
    /// shell tool definition so the model knows which shell will run commands.
    pub shell_info: &'a str,
    /// Provider passthrough fields merged into the request body top level.
    pub body_extras: &'a serde_json::Map<String, serde_json::Value>,
    /// Whether the request asks for SSE streaming (`stream` in the body).
    pub stream: bool,
}

/// Parsed model reply.
#[derive(Debug, Clone)]
pub struct ChatResponse {
    /// Text content, if any.
    pub content: Option<String>,
    /// Reasoning trace that must be persisted and replayed verbatim.
    pub reasoning_content: Option<String>,
    /// Tool calls requested by the model (may be empty; only the first is executed).
    pub tool_calls: Vec<ToolCall>,
    /// Token usage, if reported.
    pub usage: Option<Usage>,
    /// Unknown message-level fields returned by the provider, preserved verbatim.
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Anything that can answer a [`ChatRequest`].
pub trait Provider {
    /// Send the request and return the parsed response.
    fn chat(&self, request: &ChatRequest<'_>) -> Result<ChatResponse, ProviderError>;

    /// Send a streaming request, forwarding each parsed delta to `on_delta`,
    /// and return the same aggregated response shape as [`Provider::chat`].
    #[allow(dead_code)] // remove once loop wires streaming
    fn chat_stream(
        &self,
        request: &ChatRequest<'_>,
        on_delta: &mut dyn FnMut(&sse::Delta),
    ) -> Result<ChatResponse, ProviderError>;
}

/// Provider failures mapped to gish exit codes by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// Provider returned a non-2xx HTTP status; `body` is truncated for diagnostics.
    Http {
        /// HTTP status code.
        status: u16,
        /// First 500 characters of the response body.
        body: String,
    },
    /// Response body could not be parsed as expected.
    Parse {
        /// Human-readable parse error.
        message: String,
        /// First 500 characters of the raw response body.
        body: String,
    },
    /// Network/transport failure (DNS, TLS, connection reset, ...).
    Transport(String),
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProviderError::Http { status, body } => {
                write!(f, "provider returned HTTP {status}: {}", clip500(body))
            }
            ProviderError::Parse { message, body } => {
                write!(
                    f,
                    "invalid provider response: {message}; raw: {}",
                    clip500(body)
                )
            }
            ProviderError::Transport(msg) => write!(f, "provider request failed: {msg}"),
        }
    }
}

impl std::error::Error for ProviderError {}

fn clip500(s: &str) -> String {
    s.chars().take(500).collect()
}
