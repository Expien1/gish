//! Config template generation for `gish --init`.

use std::path::Path;

use super::parse::escape_toml_string;

pub fn init_template(shell_path: Option<&str>) -> String {
    let shell_line = match shell_path {
        Some(path) => format!("\"{}\"", escape_toml_string(path)),
        None => "\"\"".to_string(),
    };
    format!(
        r#"# gish configuration (created by `gish --init`)
# Provider-specific optional fields (thinking switches, headers, temperature, ...)
# are documented in templates/providers/<vendor>.toml; copy the ones you need.

[provider]
api_key = ""                      # required: provider API key; obfuscated and written back on first run
base_url = ""                     # required: API base URL without /chat/completions
model = ""                        # required: model name

[runtime]
shell = {shell_line}  # shell executable; auto-detected and pinned to an absolute path
max_turns = 1024                  # max provider turns per run; 0 = unlimited
max_tool_result_chars = 20000     # max chars kept from one tool result; 0 = unlimited
obfuscate_api_key = true          # obfuscate a plaintext api_key and write it back on first run
enable_tools = true               # false = plain text chat (no shell tool sent)
save_context = true               # false = do not write this run's messages or repairs to the context file

[output]
format = "text"                   # text | json | jsonl
metadata = false                  # JSON only: include aggregate usage
tools = "off"                     # off | call_only | all
thinking = false                  # include model reasoning_content
stream = false                    # stream plain-text output (not with json/jsonl output)
color = "auto"                    # auto | always | never

[repair]
invalid_lines = true              # delete malformed JSON lines after line 1 and write back
tool_pairing = true               # drop unpaired tool / tool_calls messages and write back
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
