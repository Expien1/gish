//! Input gathering from positional args, `--input`, and stdin.

use std::io::{IsTerminal, Read};
use std::path::Path;

use crate::cli::{Args, UiError};
use crate::context;

/// Resolve the `--init` system prompt from positional text/file or stdin,
/// falling back to [`context::INIT_SYSTEM_PROMPT`].
pub(crate) fn gather_init_prompt(args: &Args) -> Result<String, UiError> {
    let mut sources: Vec<String> = Vec::new();
    if !args.message.is_empty() {
        let raw = args.message.join(" ");
        let path = Path::new(&raw);
        let text = if path.is_file() {
            std::fs::read_to_string(path)
                .map_err(|e| UiError::new(1, format!("cannot read {}: {e}", path.display())))?
        } else {
            raw
        };
        sources.push(strip_bom(text));
    }
    if !std::io::stdin().is_terminal() {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|e| UiError::new(1, format!("cannot read stdin: {e}")))?;
        if !text.is_empty() {
            sources.push(strip_bom(text));
        }
    }

    match sources.len() {
        0 => Ok(context::INIT_SYSTEM_PROMPT.to_string()),
        1 => Ok(sources.pop().unwrap()),
        _ => Err(UiError::new(
            2,
            "multiple system prompt sources provided; provide positional text/file or stdin, not both",
        )),
    }
}

/// Strip a leading UTF-8 BOM when present.
pub(crate) fn strip_bom(text: String) -> String {
    match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_string(),
        None => text,
    }
}

/// Resolve an input argument: an existing file path is read as text, otherwise
/// the argument itself is literal message text.
pub(crate) fn resolve_input_arg(raw: &str) -> Result<String, UiError> {
    let path = Path::new(raw);
    if path.is_file() {
        std::fs::read_to_string(path)
            .map_err(|e| UiError::new(1, format!("cannot read {}: {e}", path.display())))
    } else {
        Ok(raw.to_string())
    }
}

/// Collect text from `--input`, positional args, or piped stdin.
pub(crate) fn gather_input(args: &Args) -> Result<Option<String>, UiError> {
    let mut sources: Vec<String> = Vec::new();

    if let Some(input) = &args.input {
        sources.push(resolve_input_arg(input)?);
    }
    if !args.message.is_empty() {
        let joined = args.message.join(" ");
        sources.push(resolve_input_arg(&joined)?);
    }
    if !std::io::stdin().is_terminal() {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|e| UiError::new(1, format!("cannot read stdin: {e}")))?;
        if !text.is_empty() {
            sources.push(text);
        }
    }

    match sources.len() {
        0 => Ok(None),
        1 => Ok(sources.pop()),
        _ => Err(UiError::new(
            2,
            "multiple input sources provided; provide exactly one of --input, positional argument, or stdin",
        )),
    }
}

