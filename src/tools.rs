//! The hard-coded `shell` tool definition and argument parsing.

use serde_json::{Value, json};

/// Build the `shell` tool schema. The tool definition is generated in code
/// (never read from JSONL) so the model cannot widen its own capabilities;
/// `shell_info` adds the resolved shell path/family to the description.
pub fn shell_tool_schema(shell_info: &str) -> Value {
    let mut description = String::from(
        "Execute one shell command locally. Returns the merged stdout/stderr followed by a final status line `[exit: <code>, <time>s]` or `[timeout: killed after <n>s]`; tool errors are `gish: <message>` with `[exit: -1]`. Working directory inherits gish's cwd. stdin is closed.",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_shape_and_shell_info() {
        let schema = shell_tool_schema("");
        assert_eq!(schema["function"]["name"], "shell");
        assert_eq!(schema["function"]["parameters"]["required"][0], "command");
        let desc = schema["function"]["description"].as_str().unwrap();
        assert!(desc.contains("Execute one shell command locally"));
        assert!(!desc.contains("Current shell:"));
        let schema = shell_tool_schema("Current shell: /bin/bash (bash).");
        assert!(
            schema["function"]["description"]
                .as_str()
                .unwrap()
                .contains("Current shell: /bin/bash (bash).")
        );
    }

    #[test]
    fn invalid_arguments_degrade_to_error() {
        assert!(parse_shell_args("{not json").is_err());
        assert!(parse_shell_args("{\"timeout_s\": 5}").is_err());
        assert!(parse_shell_args("{\"command\": 123}").is_err());
        assert!(parse_shell_args("{\"command\": \"ls\", \"timeout_s\": \"soon\"}").is_err());
        assert!(parse_shell_args("[]").is_err());
    }

}
