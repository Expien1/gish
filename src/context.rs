//! `context.jsonl` persistence: loading, appending, initialization, system hash.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use crate::types::Message;

/// System prompt written by `gish --init`; users are free to edit it.
pub const INIT_SYSTEM_PROMPT: &str = "You are gish, a terminal agent. You have exactly one tool: shell. Use it to observe or change the environment. Prefer small, verifiable commands. Do not fabricate command output.";

/// Outcome of loading a context file.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// Parsed messages, in file order. `messages[0]` is always the system message.
    pub messages: Vec<Message>,
    /// Non-fatal problems to report on stderr (already prefixed with `gish: `).
    pub warnings: Vec<String>,
}

/// Load and parse `context.jsonl`.
///
/// Line 1 must be a valid `role: "system"` message. Later `system` lines are
/// ignored with a warning; malformed later lines are skipped with a warning.
pub fn load(path: &Path) -> Result<Loaded, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    parse(&text)
}

/// Parse JSONL text (see [`load`]).
pub fn parse(text: &str) -> Result<Loaded, String> {
    let mut messages = Vec::new();
    let mut warnings = Vec::new();
    let mut first_seen = false;

    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        if raw.trim().is_empty() {
            continue;
        }
        let msg: Message = match serde_json::from_str(raw) {
            Ok(m) => m,
            Err(e) => {
                if !first_seen {
                    return Err(format!("line {line_no}: invalid system message: {e}"));
                }
                warnings.push(format!("line {line_no}: invalid JSON ({e}); skipped"));
                continue;
            }
        };
        if !first_seen {
            if msg.role != "system" {
                return Err(format!(
                    "line {line_no}: first line must be a system message, found role `{}`",
                    msg.role
                ));
            }
            first_seen = true;
            messages.push(msg);
            continue;
        }
        if msg.role == "system" {
            warnings.push(format!(
                "system message at line {line_no} ignored; system must be first line"
            ));
            continue;
        }
        messages.push(msg);
    }

    if !first_seen {
        return Err("context file is empty; first line must be a system message".into());
    }
    Ok(Loaded { messages, warnings })
}

/// Append one message as a compact JSON line and flush it to disk.
///
/// Adds a leading newline first if the existing file does not end with one.
pub fn append(path: &Path, message: &Message) -> Result<(), String> {
    let line =
        serde_json::to_string(message).map_err(|e| format!("cannot serialize message: {e}"))?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;

    let needs_newline = file_needs_newline(path)?;
    let payload = if needs_newline {
        format!("\n{line}\n")
    } else {
        format!("{line}\n")
    };
    file.write_all(payload.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("cannot append to {}: {e}", path.display()))
}

fn file_needs_newline(path: &Path) -> Result<bool, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = match OpenOptions::new().read(true).open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("cannot open {}: {e}", path.display())),
    };
    let len = file
        .metadata()
        .map_err(|e| format!("cannot stat {}: {e}", path.display()))?
        .len();
    if len == 0 {
        return Ok(false);
    }
    file.seek(SeekFrom::End(-1))
        .map_err(|e| format!("cannot seek {}: {e}", path.display()))?;
    let mut last = [0u8; 1];
    file.read_exact(&mut last)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Ok(last[0] != b'\n')
}

/// Create a new context file containing the minimal system prompt.
///
/// Fails if the file already exists; never overwrites.
pub fn init(path: &Path) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                format!("{} already exists; not overwriting", path.display())
            } else {
                format!("cannot create {}: {e}", path.display())
            }
        })?;
    let msg = Message::system(INIT_SYSTEM_PROMPT);
    let line = serde_json::to_string(&msg).map_err(|e| format!("cannot serialize message: {e}"))?;
    file.write_all(format!("{line}\n").as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Stable 64-bit FNV-1a hash of a message's canonical JSON form, rendered as hex.
///
/// Used only to detect whether the system message changed during a run.
pub fn system_hash(message: &Message) -> String {
    let canonical = serde_json::to_string(message).unwrap_or_default();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in canonical.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Hash the system message (first message) of a loaded context.
pub fn context_system_hash(loaded: &Loaded) -> String {
    loaded.messages.first().map(system_hash).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{FunctionCall, ToolCall};

    fn temp_file(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gish-context-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir.join("context.jsonl")
    }

    fn system_line() -> String {
        serde_json::to_string(&Message::system("sys")).unwrap()
    }

    #[test]
    fn roundtrip_reasoning_and_tool_calls() {
        let path = temp_file("roundtrip");
        init(&path).unwrap();
        let assistant = Message::assistant(
            None,
            Some("thinking".into()),
            Some(vec![ToolCall {
                id: "call_1".into(),
                kind: "function".into(),
                function: FunctionCall {
                    name: "shell".into(),
                    arguments: "{\"command\":\"ls\"}".into(),
                },
            }]),
        );
        append(&path, &assistant).unwrap();
        append(&path, &Message::tool("call_1", "exit_code: 0\nstdout:\n")).unwrap();

        let loaded = load(&path).unwrap();
        assert_eq!(loaded.messages.len(), 3);
        assert_eq!(loaded.messages[1], assistant);
        assert_eq!(loaded.messages[2].tool_call_id.as_deref(), Some("call_1"));
        assert!(loaded.warnings.is_empty());

        // Serialization of assistant tool-call message keeps content: null.
        let json = serde_json::to_string(&assistant).unwrap();
        assert!(json.contains("\"content\":null"));
        assert!(json.contains("\"reasoning_content\":\"thinking\""));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn first_line_must_be_system() {
        let err = parse("{\"role\":\"user\",\"content\":\"hi\"}\n").unwrap_err();
        assert!(err.contains("first line must be a system message"));
        let err = parse("not json\n").unwrap_err();
        assert!(err.contains("line 1"));
        let err = parse("").unwrap_err();
        assert!(err.contains("empty"));
    }

    #[test]
    fn later_system_lines_ignored_with_warning() {
        let text = format!(
            "{}\n{}\n{}\n",
            system_line(),
            serde_json::to_string(&Message::system("second")).unwrap(),
            serde_json::to_string(&Message::user("hi")).unwrap()
        );
        let loaded = parse(&text).unwrap();
        assert_eq!(loaded.messages.len(), 2);
        assert_eq!(
            loaded.warnings,
            vec!["system message at line 2 ignored; system must be first line".to_string()]
        );
    }

    #[test]
    fn invalid_json_line_skipped_with_warning() {
        let text = format!(
            "{}\n{{broken\n{}\n",
            system_line(),
            r#"{"role":"user","content":"hi"}"#
        );
        let loaded = parse(&text).unwrap();
        assert_eq!(loaded.messages.len(), 2);
        assert_eq!(loaded.messages[1].role, "user");
        assert!(loaded.warnings[0].contains("line 2"));
        assert!(loaded.warnings[0].contains("skipped"));
    }

    #[test]
    fn append_adds_line_and_handles_missing_trailing_newline() {
        let path = temp_file("append");
        fs::write(&path, system_line()).unwrap(); // no trailing newline
        append(&path, &Message::user("hello")).unwrap();
        append(&path, &Message::assistant(Some("hi".into()), None, None)).unwrap();
        let content = fs::read_to_string(&path).unwrap();
        assert_eq!(content.lines().count(), 3);
        assert!(content.ends_with('\n'));
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.messages.len(), 3);
        assert_eq!(loaded.messages[2].content.as_deref(), Some("hi"));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn init_refuses_existing_file() {
        let path = temp_file("init");
        init(&path).unwrap();
        let err = init(&path).unwrap_err();
        assert!(err.contains("already exists"));
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.messages.len(), 1);
        assert_eq!(loaded.messages[0].role, "system");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn system_hash_detects_changes() {
        let path = temp_file("hash");
        init(&path).unwrap();
        let before = context_system_hash(&load(&path).unwrap());

        append(&path, &Message::user("hi")).unwrap();
        let after_append = context_system_hash(&load(&path).unwrap());
        assert_eq!(before, after_append);

        let edited = format!(
            "{}\n",
            serde_json::to_string(&Message::system("changed")).unwrap()
        );
        fs::write(&path, edited).unwrap();
        let after_edit = context_system_hash(&load(&path).unwrap());
        assert_ne!(before, after_edit);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
