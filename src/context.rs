//! `context.jsonl` persistence: loading, appending, initialization, system hash.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::types::Message;

/// System prompt written by `gish --init`; users are free to edit it.
pub const INIT_SYSTEM_PROMPT: &str = "You are gish, a terminal assistant. Complete the user's request accurately and efficiently however you judge best, and be concise.";

/// Which automatic repairs are enabled while loading a context file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Repair {
    /// Delete invalid JSON lines after line 1 and write the file back.
    pub invalid_lines: bool,
    /// Drop unpaired `tool` / `tool_calls` messages and write the file back.
    pub tool_pairing: bool,
}

impl Default for Repair {
    fn default() -> Self {
        Self {
            invalid_lines: true,
            tool_pairing: true,
        }
    }
}

/// Outcome of loading a context file.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// Parsed messages, in file order. `messages[0]` is always the system message.
    pub messages: Vec<Message>,
    /// Non-fatal problems to report on stderr (already prefixed with `gish: `).
    pub warnings: Vec<String>,
}

/// Load and parse `context.jsonl`, repairing broken tool-call/tool pairings on disk.
///
/// Line 1 must be a valid `role: "system"` message. Later `system` lines are
/// ignored with a warning; malformed later lines are skipped with a warning.
/// If an assistant `tool_calls` message or one of its `tool` responses is
/// missing its counterpart, the orphaned half is removed and the repaired file
/// is written back atomically (with warnings describing every change).
pub fn load(path: &Path, repair: &Repair) -> Result<Loaded, String> {
    load_internal(path, repair, true)
}

/// Like [`load`], but apply repairs in memory only and never write the file.
pub fn load_readonly(path: &Path, repair: &Repair) -> Result<Loaded, String> {
    load_internal(path, repair, false)
}

fn load_internal(path: &Path, repair: &Repair, write_back: bool) -> Result<Loaded, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let parsed = parse_internal(&text, repair)?;
    if parsed.repaired && write_back {
        write_repaired(path, &parsed.kept_lines)?;
    }
    Ok(Loaded {
        messages: parsed.messages,
        warnings: parsed.warnings,
    })
}

/// Conversation-state backend for a run: the context file on disk, or an
/// in-memory snapshot (used when `[runtime] save_context` is false).
///
/// Both backends apply `[repair]` identically and reload on every turn; only
/// the disk backend writes anything.
pub enum ContextStore {
    /// Reads/writes the context file (default).
    Disk(PathBuf),
    /// Holds the context text in memory; repairs stay in memory and appends
    /// never touch the file.
    Memory(String),
}

impl ContextStore {
    /// Use the context file on disk.
    pub fn disk(path: &Path) -> Self {
        Self::Disk(path.to_path_buf())
    }

    /// Snapshot the context file into memory without ever writing it back.
    pub fn memory(path: &Path) -> Result<Self, String> {
        let text =
            fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Ok(Self::Memory(text))
    }

    /// Load and parse the current state, applying `[repair]` rules.
    pub fn load(&mut self, repair: &Repair) -> Result<Loaded, String> {
        match self {
            Self::Disk(path) => load(path, repair),
            Self::Memory(text) => {
                let parsed = parse_internal(text, repair)?;
                if parsed.repaired {
                    // Keep repairs in memory so later reloads in this run see
                    // the same state the disk backend would have written.
                    *text = format!("{}\n", parsed.kept_lines.join("\n"));
                }
                Ok(Loaded {
                    messages: parsed.messages,
                    warnings: parsed.warnings,
                })
            }
        }
    }

    /// Append one message as a compact JSON line.
    pub fn append(&mut self, message: &Message) -> Result<(), String> {
        match self {
            Self::Disk(path) => append(path, message),
            Self::Memory(text) => {
                let line = serde_json::to_string(message)
                    .map_err(|e| format!("cannot serialize message: {e}"))?;
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(&line);
                text.push('\n');
                Ok(())
            }
        }
    }
}

/// Parse JSONL text in memory, applying the same repair rules as [`load`].
#[cfg(test)]
pub fn parse(text: &str) -> Result<Loaded, String> {
    let parsed = parse_internal(text, &Repair::default())?;
    Ok(Loaded {
        messages: parsed.messages,
        warnings: parsed.warnings,
    })
}

#[derive(Clone)]
struct Entry {
    line_no: usize,
    raw: String,
    msg: Message,
    changed: bool,
}

struct Parsed {
    messages: Vec<Message>,
    warnings: Vec<String>,
    kept_lines: Vec<String>,
    repaired: bool,
}

fn parse_internal(text: &str, repair: &Repair) -> Result<Parsed, String> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut warnings = Vec::new();
    let mut first_seen = false;
    let mut removed_invalid = false;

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
                if !repair.invalid_lines {
                    return Err(format!(
                        "line {line_no}: invalid JSON line ({e}); repair.invalid_lines is false"
                    ));
                }
                removed_invalid = true;
                warnings.push(format!("line {line_no}: removed invalid JSON line ({e})"));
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
            entries.push(Entry {
                line_no,
                raw: raw.to_string(),
                msg,
                changed: false,
            });
            continue;
        }
        if msg.role == "system" {
            warnings.push(format!(
                "system message at line {line_no} ignored; system must be first line"
            ));
            continue;
        }
        entries.push(Entry {
            line_no,
            raw: raw.to_string(),
            msg,
            changed: false,
        });
    }

    if !first_seen {
        return Err("context file is empty; first line must be a system message".into());
    }

    let warnings_before = warnings.len();
    let (kept, tool_repaired) = repair_tool_pairing(entries, &mut warnings);
    if tool_repaired && !repair.tool_pairing {
        return Err(format!(
            "broken tool pairing ({}); repair.tool_pairing is false",
            warnings[warnings_before..].join("; ")
        ));
    }
    let repaired = removed_invalid || tool_repaired;
    let messages = kept.iter().map(|e| e.msg.clone()).collect();
    let kept_lines = kept
        .iter()
        .map(|e| {
            if e.changed {
                serde_json::to_string(&e.msg).unwrap_or_else(|_| e.raw.clone())
            } else {
                e.raw.clone()
            }
        })
        .collect();
    Ok(Parsed {
        messages,
        warnings,
        kept_lines,
        repaired,
    })
}

/// Drop orphaned `tool` responses and unmatched assistant `tool_calls`.
///
/// A `tool` message is valid only if it directly follows the assistant message
/// whose `tool_calls` contains its `tool_call_id`; an assistant `tool_call` is
/// valid only if a matching `tool` response directly follows.
fn repair_tool_pairing(entries: Vec<Entry>, warnings: &mut Vec<String>) -> (Vec<Entry>, bool) {
    let mut kept: Vec<Entry> = Vec::new();
    let mut repaired = false;
    let mut i = 0;
    while i < entries.len() {
        let entry = &entries[i];
        if entry.msg.role == "assistant"
            && let Some(calls) = entry.msg.tool_calls.clone().filter(|c| !c.is_empty())
        {
            // Collect the contiguous block of tool messages following the assistant.
            let mut j = i + 1;
            while j < entries.len() && entries[j].msg.role == "tool" {
                j += 1;
            }
            let following = &entries[i + 1..j];
            let mut used = vec![false; following.len()];
            let mut kept_calls = Vec::new();
            for call in &calls {
                let matched = following.iter().enumerate().position(|(k, t)| {
                    !used[k] && t.msg.tool_call_id.as_deref() == Some(call.id.as_str())
                });
                match matched {
                    Some(k) => {
                        used[k] = true;
                        kept_calls.push(call.clone());
                    }
                    None => {
                        repaired = true;
                        warnings.push(format!(
                            "line {}: dropped tool_call `{}` (no matching tool message)",
                            entry.line_no, call.id
                        ));
                    }
                }
            }
            let mut surviving_tools = Vec::new();
            for (k, tool) in following.iter().enumerate() {
                if used[k] {
                    surviving_tools.push(tool.clone());
                } else {
                    repaired = true;
                    warnings.push(format!(
                        "line {}: dropped orphan tool message (tool_call_id `{}`)",
                        tool.line_no,
                        tool.msg.tool_call_id.as_deref().unwrap_or("")
                    ));
                }
            }
            if kept_calls.len() == calls.len() {
                kept.push(entry.clone());
            } else if !kept_calls.is_empty() {
                let mut fixed = entry.clone();
                fixed.msg.tool_calls = Some(kept_calls);
                fixed.changed = true;
                kept.push(fixed);
            } else {
                let has_text = entry
                    .msg
                    .content
                    .as_deref()
                    .map(|t| !t.trim().is_empty())
                    .unwrap_or(false);
                if has_text {
                    let mut fixed = entry.clone();
                    fixed.msg.tool_calls = None;
                    fixed.changed = true;
                    kept.push(fixed);
                } else {
                    repaired = true;
                    warnings.push(format!(
                        "line {}: dropped assistant tool-call message (no matching tool responses)",
                        entry.line_no
                    ));
                }
            }
            kept.extend(surviving_tools);
            i = j;
            continue;
        }
        if entry.msg.role == "tool" {
            repaired = true;
            warnings.push(format!(
                "line {}: dropped orphan tool message (tool_call_id `{}`)",
                entry.line_no,
                entry.msg.tool_call_id.as_deref().unwrap_or("")
            ));
            i += 1;
            continue;
        }
        kept.push(entry.clone());
        i += 1;
    }
    (kept, repaired)
}

fn write_repaired(path: &Path, lines: &[String]) -> Result<(), String> {
    let content = format!("{}\n", lines.join("\n"));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("context.jsonl");
    let tmp = path.with_file_name(format!(".{file_name}.repair-{}.tmp", std::process::id()));
    let written = fs::write(&tmp, &content).and_then(|_| fs::rename(&tmp, path));
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        fs::write(path, &content)
            .map_err(|e2| format!("cannot repair {}: {e}; {}", path.display(), e2))?;
    }
    Ok(())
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

/// Create a new context file whose first line is `system_prompt`.
///
/// Fails if the file already exists; never overwrites.
pub fn init(path: &Path, system_prompt: &str) -> Result<(), String> {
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
    let msg = Message::system(system_prompt);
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

    #[test]
    fn memory_store_repairs_in_memory_and_appends_without_touching_disk() {
        let path = temp_file("memory-store");
        let original = format!(
            "{}\n{}",
            system_line(),
            "not json\n{\"role\":\"assistant\",\"content\":\"ok\"}\n"
        );
        fs::write(&path, &original).unwrap();

        let mut store = ContextStore::memory(&path).unwrap();
        let loaded = store.load(&Repair::default()).unwrap();
        assert_eq!(loaded.messages.len(), 2);
        assert_eq!(loaded.warnings.len(), 1);
        // Second load sees the repaired in-memory state (no repeated warning).
        let again = store.load(&Repair::default()).unwrap();
        assert!(again.warnings.is_empty());
        assert_eq!(again.messages.len(), 2);
        // Disk file is untouched by loads and appends.
        assert_eq!(fs::read_to_string(&path).unwrap(), original);

        store.append(&Message::user("next")).expect("memory append");
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        let after = store.load(&Repair::default()).unwrap();
        assert_eq!(after.messages.len(), 3);
        assert_eq!(after.messages[2].content.as_deref(), Some("next"));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn memory_store_append_matches_disk_store() {
        let path = temp_file("memory-newline");
        fs::write(&path, system_line()).unwrap(); // no trailing newline
        let mut store = ContextStore::memory(&path).unwrap();

        let disk_path = temp_file("disk-newline");
        fs::write(&disk_path, system_line()).unwrap();
        let mut disk = ContextStore::disk(&disk_path);

        let msg = Message::user("hello");
        store.append(&msg).unwrap();
        disk.append(&msg).unwrap();
        let mem_loaded = store.load(&Repair::default()).unwrap();
        let disk_loaded = disk.load(&Repair::default()).unwrap();
        assert_eq!(mem_loaded.messages, disk_loaded.messages);
        assert_eq!(mem_loaded.messages.len(), 2);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
        fs::remove_dir_all(disk_path.parent().unwrap()).unwrap();
    }

    #[test]
    fn memory_store_respects_disabled_repair_and_bad_first_line() {
        let path = temp_file("memory-repair-off");
        fs::write(&path, format!("{}\nnot json\n", system_line())).unwrap();
        let mut store = ContextStore::memory(&path).unwrap();
        let err = store
            .load(&Repair {
                invalid_lines: false,
                tool_pairing: true,
            })
            .unwrap_err();
        assert!(err.contains("repair.invalid_lines is false"), "{err}");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();

        let path = temp_file("memory-bad-first");
        fs::write(&path, "not json\n").unwrap();
        let mut store = ContextStore::memory(&path).unwrap();
        let err = store.load(&Repair::default()).unwrap_err();
        assert!(err.contains("invalid system message"), "{err}");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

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
        init(&path, INIT_SYSTEM_PROMPT).unwrap();
        let assistant = Message::assistant(
            None,
            Some("thinking".into()),
            Some(vec![ToolCall {
                id: "call_1".into(),
                kind: "function".into(),
                function: FunctionCall {
                    name: "shell".into(),
                    arguments: "{\"command\":\"ls\"}".into(),
                    extra: Default::default(),
                },
                extra: Default::default(),
            }]),
        );
        append(&path, &assistant).unwrap();
        append(&path, &Message::tool("call_1", "[exit: 0, 0.0s]")).unwrap();

        let loaded = load(&path, &Repair::default()).unwrap();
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
    fn load_readonly_repairs_in_memory_without_writing() {
        let path = temp_file("readonly");
        let original = format!(
            "{}\n{{broken\n{}\n",
            system_line(),
            r#"{"role":"user","content":"hi"}"#
        );
        fs::write(&path, &original).unwrap();
        let repair = Repair::default();

        let loaded = load_readonly(&path, &repair).unwrap();
        assert_eq!(loaded.messages.len(), 2);
        assert_eq!(loaded.messages[1].content.as_deref(), Some("hi"));
        assert_eq!(loaded.warnings.len(), 1);
        assert!(loaded.warnings[0].contains("removed invalid JSON line"));
        // File must stay byte-for-byte identical.
        assert_eq!(fs::read_to_string(&path).unwrap(), original);

        // Repair disabled still errors and leaves the file untouched.
        let repair_off = Repair {
            invalid_lines: false,
            tool_pairing: true,
        };
        let err = load_readonly(&path, &repair_off).unwrap_err();
        assert!(err.contains("repair.invalid_lines is false"), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), original);

        // Warnings match the writing loader.
        let written = load(&path, &repair).unwrap();
        assert_eq!(written.warnings, loaded.warnings);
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
    fn invalid_json_line_removed_with_warning() {
        let text = format!(
            "{}\n{{broken\n{}\n",
            system_line(),
            r#"{"role":"user","content":"hi"}"#
        );
        let loaded = parse(&text).unwrap();
        assert_eq!(loaded.messages.len(), 2);
        assert_eq!(loaded.messages[1].role, "user");
        assert!(loaded.warnings[0].contains("line 2"));
        assert!(loaded.warnings[0].contains("removed invalid JSON"));

        // File-backed load removes the invalid line and rewrites the file.
        let path = temp_file("invalid-line-rewrite");
        fs::write(&path, &text).unwrap();
        let loaded = load(&path, &Repair::default()).unwrap();
        assert_eq!(loaded.warnings.len(), 1);
        let repaired = fs::read_to_string(&path).unwrap();
        assert_eq!(repaired.lines().count(), 2);
        assert!(!repaired.contains("{broken"));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn unknown_role_is_preserved_for_api_error() {
        let text = format!(
            "{}\n{}\n",
            system_line(),
            r#"{"role":"weird_role","content":"x"}"#
        );
        let loaded = parse(&text).unwrap();
        assert_eq!(loaded.messages.len(), 2);
        assert_eq!(loaded.messages[1].role, "weird_role");
        assert!(loaded.warnings.is_empty());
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
        let loaded = load(&path, &Repair::default()).unwrap();
        assert_eq!(loaded.messages.len(), 3);
        assert_eq!(loaded.messages[2].content.as_deref(), Some("hi"));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn init_refuses_existing_file() {
        let path = temp_file("init");
        init(&path, INIT_SYSTEM_PROMPT).unwrap();
        let err = init(&path, INIT_SYSTEM_PROMPT).unwrap_err();
        assert!(err.contains("already exists"));
        let loaded = load(&path, &Repair::default()).unwrap();
        assert_eq!(loaded.messages.len(), 1);
        assert_eq!(loaded.messages[0].role, "system");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn system_hash_detects_changes() {
        let path = temp_file("hash");
        init(&path, INIT_SYSTEM_PROMPT).unwrap();
        let before = context_system_hash(&load(&path, &Repair::default()).unwrap());

        append(&path, &Message::user("hi")).unwrap();
        let after_append = context_system_hash(&load(&path, &Repair::default()).unwrap());
        assert_eq!(before, after_append);

        let edited = format!(
            "{}\n",
            serde_json::to_string(&Message::system("changed")).unwrap()
        );
        fs::write(&path, edited).unwrap();
        let after_edit = context_system_hash(&load(&path, &Repair::default()).unwrap());
        assert_ne!(before, after_edit);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    fn write_lines(path: &std::path::Path, lines: &[String]) {
        fs::write(path, format!("{}\n", lines.join("\n"))).unwrap();
    }

    fn assistant_call_line(id: &str, content: Option<&str>) -> String {
        let msg = Message::assistant(
            content.map(str::to_string),
            Some("r".into()),
            Some(vec![ToolCall {
                id: id.into(),
                kind: "function".into(),
                function: FunctionCall {
                    name: "shell".into(),
                    arguments: "{\"command\":\"ls\"}".into(),
                    extra: Default::default(),
                },
                extra: Default::default(),
            }]),
        );
        serde_json::to_string(&msg).unwrap()
    }

    #[test]
    fn orphan_tool_message_is_removed_and_file_rewritten() {
        let path = temp_file("orphan-tool");
        let lines = vec![
            system_line(),
            serde_json::to_string(&Message::tool("call_missing", "out")).unwrap(),
            serde_json::to_string(&Message::user("hi")).unwrap(),
        ];
        write_lines(&path, &lines);

        let loaded = load(&path, &Repair::default()).unwrap();
        assert_eq!(loaded.messages.len(), 2);
        assert_eq!(loaded.messages[1].role, "user");
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.contains("dropped orphan tool message") && w.contains("call_missing"))
        );
        let repaired = fs::read_to_string(&path).unwrap();
        assert_eq!(repaired.lines().count(), 2);
        assert!(!repaired.contains("call_missing"));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn missing_tool_response_drops_unmatched_tool_calls() {
        let path = temp_file("missing-tool");
        let lines = vec![
            system_line(),
            assistant_call_line("call_x", None),
            serde_json::to_string(&Message::user("next")).unwrap(),
        ];
        write_lines(&path, &lines);

        let loaded = load(&path, &Repair::default()).unwrap();
        assert_eq!(loaded.messages.len(), 2);
        assert_eq!(loaded.messages[1].role, "user");
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.contains("dropped tool_call `call_x`"))
        );
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.contains("dropped assistant tool-call message"))
        );
        let repaired = fs::read_to_string(&path).unwrap();
        assert_eq!(repaired.lines().count(), 2);
        assert!(!repaired.contains("call_x"));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn assistant_with_text_survives_dropped_tool_calls() {
        let path = temp_file("text-assistant");
        let lines = vec![
            system_line(),
            assistant_call_line("call_x", Some("partial answer")),
            serde_json::to_string(&Message::user("next")).unwrap(),
        ];
        write_lines(&path, &lines);

        let loaded = load(&path, &Repair::default()).unwrap();
        assert_eq!(loaded.messages.len(), 3);
        let kept = &loaded.messages[1];
        assert_eq!(kept.role, "assistant");
        assert_eq!(kept.content.as_deref(), Some("partial answer"));
        assert_eq!(kept.tool_calls, None);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn partial_multi_tool_calls_keeps_only_matched_pair() {
        let path = temp_file("partial-multi");
        let assistant = Message::assistant(
            None,
            Some("r".into()),
            Some(vec![
                ToolCall {
                    id: "call_a".into(),
                    kind: "function".into(),
                    function: FunctionCall {
                        name: "shell".into(),
                        arguments: "{\"command\":\"a\"}".into(),
                        extra: Default::default(),
                    },
                    extra: Default::default(),
                },
                ToolCall {
                    id: "call_b".into(),
                    kind: "function".into(),
                    function: FunctionCall {
                        name: "shell".into(),
                        arguments: "{\"command\":\"b\"}".into(),
                        extra: Default::default(),
                    },
                    extra: Default::default(),
                },
            ]),
        );
        let lines = vec![
            system_line(),
            serde_json::to_string(&assistant).unwrap(),
            serde_json::to_string(&Message::tool("call_a", "a-out")).unwrap(),
            serde_json::to_string(&Message::tool("call_zzz", "z-out")).unwrap(),
            serde_json::to_string(&Message::user("next")).unwrap(),
        ];
        write_lines(&path, &lines);

        let loaded = load(&path, &Repair::default()).unwrap();
        assert_eq!(loaded.messages.len(), 4); // system, assistant(call_a), tool(call_a), user
        let kept_assistant = &loaded.messages[1];
        let calls = kept_assistant.tool_calls.as_ref().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "call_a");
        assert_eq!(loaded.messages[2].tool_call_id.as_deref(), Some("call_a"));
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.contains("dropped tool_call `call_b`"))
        );
        assert!(
            loaded
                .warnings
                .iter()
                .any(|w| w.contains("dropped orphan tool message") && w.contains("call_zzz"))
        );
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn valid_tool_pairing_is_not_rewritten() {
        let path = temp_file("valid-pair");
        init(&path, INIT_SYSTEM_PROMPT).unwrap();
        append(&path, &Message::user("hi")).unwrap();
        append(
            &path,
            &Message::assistant(
                None,
                Some("r".into()),
                Some(vec![ToolCall {
                    id: "call_1".into(),
                    kind: "function".into(),
                    function: FunctionCall {
                        name: "shell".into(),
                        arguments: "{\"command\":\"ls\"}".into(),
                        extra: Default::default(),
                    },
                    extra: Default::default(),
                }]),
            ),
        )
        .unwrap();
        append(&path, &Message::tool("call_1", "out")).unwrap();
        let before = fs::read_to_string(&path).unwrap();

        let loaded = load(&path, &Repair::default()).unwrap();
        assert_eq!(loaded.messages.len(), 4);
        assert!(loaded.warnings.is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn disabled_invalid_lines_repair_errors_without_modifying_file() {
        let path = temp_file("no-invalid-repair");
        let text = format!(
            "{}\n{{broken\n{}\n",
            system_line(),
            r#"{"role":"user","content":"hi"}"#
        );
        fs::write(&path, &text).unwrap();
        let repair = Repair {
            invalid_lines: false,
            tool_pairing: true,
        };
        let err = load(&path, &repair).unwrap_err();
        assert!(err.contains("line 2"), "{err}");
        assert!(err.contains("repair.invalid_lines is false"), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn disabled_tool_pairing_repair_errors_without_modifying_file() {
        let repair = Repair {
            invalid_lines: true,
            tool_pairing: false,
        };
        for lines in [
            vec![
                system_line(),
                serde_json::to_string(&Message::tool("call_x", "out")).unwrap(),
                serde_json::to_string(&Message::user("hi")).unwrap(),
            ],
            vec![
                system_line(),
                assistant_call_line("call_x", None),
                serde_json::to_string(&Message::user("next")).unwrap(),
            ],
        ] {
            let path = temp_file("no-tool-repair");
            write_lines(&path, &lines);
            let before = fs::read_to_string(&path).unwrap();
            let err = load(&path, &repair).unwrap_err();
            assert!(err.contains("repair.tool_pairing is false"), "{err}");
            assert!(err.contains("line 2"), "{err}");
            assert_eq!(fs::read_to_string(&path).unwrap(), before);
            fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }
}
