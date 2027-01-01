//! Line-preserving writes back into an existing config file.

use std::path::Path;

use super::parse::{escape_toml_string, strip_comment};

pub fn write_api_key(path: &Path, stored: &str) -> Result<(), String> {
    write_string_setting(path, "provider", "api_key", stored)
}

/// Persist `shell = "<path>"` under `[runtime]` in an existing config file,
/// preserving all other lines, comments and formatting.
pub fn write_shell_setting(path: &Path, shell_path: &str) -> Result<(), String> {
    write_string_setting(path, "runtime", "shell", shell_path)
}

/// Replace `key = "<value>"` within `[<section>]`, keeping any trailing inline
/// comment; inserts the line after the section header when absent.
fn write_string_setting(
    path: &Path,
    section_name: &str,
    key_name: &str,
    value: &str,
) -> Result<(), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let new_line = format!("{key_name} = \"{}\"", escape_toml_string(value));
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut section: Option<String> = None;
    let mut section_header: Option<usize> = None;
    let mut replaced = false;
    for (i, line) in lines.iter_mut().enumerate() {
        let code = strip_comment(line).trim();
        if code.starts_with('[') && code.ends_with(']') {
            section = Some(code[1..code.len() - 1].trim().to_string());
            if section.as_deref() == Some(section_name) {
                section_header = Some(i);
            }
            continue;
        }
        if section.as_deref() == Some(section_name)
            && let Some((key, _)) = code.split_once('=')
            && key.trim() == key_name
        {
            let trimmed_start = line.len() - line.trim_start().len();
            let trailing = line[trimmed_start + code.len()..].trim();
            *line = if trailing.is_empty() {
                new_line.clone()
            } else {
                format!("{new_line}  {trailing}")
            };
            replaced = true;
            break;
        }
    }
    if !replaced {
        match section_header {
            Some(idx) => lines.insert(idx + 1, new_line),
            None => {
                lines.push(format!("[{section_name}]"));
                lines.push(new_line);
            }
        }
    }
    let content = format!("{}\n", lines.join("\n"));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("gish.toml");
    let tmp = path.with_file_name(format!(".{file_name}.write-{}.tmp", std::process::id()));
    let written = std::fs::write(&tmp, &content).and_then(|_| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(path, &content)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(())
}
