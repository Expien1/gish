//! Shared data types crossing module boundaries.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A single entry in `context.jsonl` / an element of the provider `messages` array.
///
/// Optional fields are omitted on serialization when absent, except `content`,
/// which is always present so assistant tool-call messages serialize `content: null`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// Message role: `system`, `user`, `assistant`, or `tool`.
    pub role: String,
    /// Text content; `None` serializes as JSON `null` (assistant tool-call messages).
    pub content: Option<String>,
    /// DeepSeek reasoning trace; must be replayed verbatim on every subsequent request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
    /// Tool calls requested by the assistant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    /// Id of the assistant tool call this tool message answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// Provider-specific fields preserved verbatim across disk round-trips
    /// (e.g. Doubao `encrypted_content`) and replayed on later requests.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Message {
    /// Construct a `role: "system"` message.
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".into(),
            content: Some(content.into()),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: None,
            extra: serde_json::Map::new(),
        }
    }

    /// Construct a `role: "user"` message.
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: Some(content.into()),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: None,
            extra: serde_json::Map::new(),
        }
    }

    /// Construct a `role: "assistant"` message, optionally carrying tool calls.
    pub fn assistant(
        content: Option<String>,
        reasoning_content: Option<String>,
        tool_calls: Option<Vec<ToolCall>>,
    ) -> Self {
        Self {
            role: "assistant".into(),
            content,
            reasoning_content,
            tool_calls,
            tool_call_id: None,
            extra: serde_json::Map::new(),
        }
    }

    /// Construct a `role: "tool"` message answering `tool_call_id`.
    pub fn tool(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".into(),
            content: Some(content.into()),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: Some(tool_call_id.into()),
            extra: serde_json::Map::new(),
        }
    }
}

/// A tool call requested by the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    /// Provider-assigned call id, paired with the following tool message.
    pub id: String,
    /// Always `"function"` for the shell tool.
    #[serde(rename = "type", default = "default_tool_type")]
    pub kind: String,
    /// Function name and raw JSON arguments string.
    pub function: FunctionCall,
}

fn default_tool_type() -> String {
    "function".into()
}

/// Function name plus raw JSON-encoded arguments string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunctionCall {
    /// Tool name, always `"shell"` for gish v1.
    pub name: String,
    /// JSON object encoded as a string, e.g. `{"command":"ls"}`.
    pub arguments: String,
}

/// Token usage reported by the provider. Supports both DeepSeek top-level cache
/// fields and OpenAI's nested `prompt_tokens_details.cached_tokens`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    /// Total prompt tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_tokens: Option<u64>,
    /// Total completion tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_tokens: Option<u64>,
    /// DeepSeek: prompt tokens served from cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_cache_hit_tokens: Option<u64>,
    /// DeepSeek: prompt tokens not served from cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_cache_miss_tokens: Option<u64>,
    /// OpenAI-style nested cache details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_tokens_details: Option<PromptTokensDetails>,
}

/// OpenAI-style prompt token details.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PromptTokensDetails {
    /// OpenAI: prompt tokens served from cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_tokens: Option<u64>,
}

impl Usage {
    /// Cache-hit prompt tokens, preferring the DeepSeek top-level field.
    pub fn cache_hit_tokens(&self) -> Option<u64> {
        self.prompt_cache_hit_tokens.or_else(|| {
            self.prompt_tokens_details
                .as_ref()
                .and_then(|d| d.cached_tokens)
        })
    }

    /// Cache-miss prompt tokens, preferring the DeepSeek top-level field.
    pub fn cache_miss_tokens(&self) -> Option<u64> {
        self.prompt_cache_miss_tokens.or_else(|| {
            let hit = self.cache_hit_tokens()?;
            let total = self.prompt_tokens?;
            Some(total.saturating_sub(hit))
        })
    }
}

/// Result of running one shell command.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellOutput {
    /// Process exit code; `None` when the command timed out before exiting.
    pub exit_code: Option<i32>,
    /// Merged stdout+stderr, middle-truncated when larger than `OUTPUT_MAX_CHARS`.
    pub output: String,
    /// Whether the command was killed by the timeout.
    pub timed_out: bool,
    /// Wall-clock execution time in seconds.
    pub duration_s: f64,
    /// Path to the full, untruncated output if truncation occurred.
    pub full_output_path: Option<PathBuf>,
}

impl ShellOutput {
    /// Render this result as the text content of a `role: "tool"` message.
    pub fn tool_content(&self) -> String {
        let mut content = self.output.clone();
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        if let Some(path) = &self.full_output_path {
            content.push_str(&format!("[full output: {}]\n", path.display()));
        }
        if self.timed_out {
            content.push_str(&format!(
                "[timeout: killed after {}s]",
                self.duration_s.round() as u64
            ));
        } else {
            let exit = match self.exit_code {
                Some(code) => code.to_string(),
                None => "none".into(),
            };
            content.push_str(&format!("[exit: {}, {:.1}s]", exit, self.duration_s));
        }
        content
    }
}
