//! Config template generation for `gish --init`.

use std::path::Path;

use super::parse::escape_toml_string;
use super::{DEFAULT_BASE_URL, DEFAULT_MODEL};

pub fn init_template(shell_path: Option<&str>) -> String {
    let shell_line = match shell_path {
        Some(path) => format!("\"{}\"", escape_toml_string(path)),
        None => "\"\"".to_string(),
    };
    format!(
        r#"# gish configuration (created by `gish --init`)

# Provider options: provider-side settings, not gish runtime defaults.
# gish has built-in fallbacks for base_url/model when omitted; uncomment to override.
[provider]
# api_key = "sk-..."                  # required to run the agent; fill it in manually
# base_url = "{DEFAULT_BASE_URL}"
# model = "{DEFAULT_MODEL}"
# reasoning_effort = "high"           # minimal|low|medium|high|xhigh|max|ultra
# max_tokens = 4096                   # optional completion token cap
# Any other key in [provider] is merged into the request body as-is
# (provider-specific switches); gish ignores `messages`, `tools`, `tool_choice`,
# and `stream`. Extra HTTP headers go in `headers`.
# thinking = {{ type = "enabled", clear_thinking = false }}
# enable_thinking = true
# temperature = 0.7
# stop = ["END"]
# headers = {{ "X-Custom" = "value" }}

# gish runtime defaults (explicitly filled in).
[runtime]
shell = {shell_line}  # shell executable; auto-detected and pinned to an absolute path
max_turns = 0                         # max provider turns per run; 0 = unlimited
obfuscate_api_key = true              # obfuscate a plaintext api_key and write it back
enable_tools = true                   # false = pure text chat (no shell tool sent)

# Output policy defaults (explicitly filled in).
[output]
format = "text"                       # text | json
metadata = false                      # JSON only: include aggregate usage
tools = "off"                         # off | call_only | all
thinking = false                      # include model reasoning_content
color = "auto"                        # auto | always | never

# Context auto-repair (explicitly filled in).
[repair]
invalid_lines = true                  # delete malformed JSON lines after line 1
tool_pairing = true                   # drop unpaired tool / tool_calls messages
"#
    )
}

/// Write the initial config template to `path`. Returns `Ok(false)` (leaving the
/// file untouched) when it already exists.
pub fn write_init_template(path: &Path, shell_path: Option<&str>) -> Result<bool, String> {
    use std::io::Write;
    let mut file = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(format!("cannot create {}: {e}", path.display())),
    };
    file.write_all(init_template(shell_path).as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(true)
}
