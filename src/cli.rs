//! CLI argument definitions, help text, and conflict rules.

use std::path::PathBuf;

use argh::FromArgs;

use crate::config::{ColorChoice, OutputFormat, ToolOutputMode};

/// Default context file name when `--context` is not given.
pub(crate) const DEFAULT_CONTEXT_FILE: &str = "gish.jsonl";

/// gish - single-command terminal agent harness
#[derive(FromArgs)]
pub(crate) struct Args {
    /// context JSONL file (default: gish.jsonl)
    #[argh(option, short = 'c')]
    pub(crate) context: Option<PathBuf>,
    /// config TOML file (default: nearest gish.toml, then user config)
    #[argh(option, short = 'f')]
    pub(crate) config: Option<PathBuf>,
    /// input text or existing file path (same as MESSAGE; no short form)
    #[argh(option)]
    pub(crate) input: Option<String>,
    /// create gish.jsonl and gish.toml templates; exit
    #[argh(switch, short = 'i')]
    pub(crate) init: bool,
    /// obfuscate a plaintext api_key in its config file and exit
    #[argh(switch)]
    pub(crate) obfuscate_key: bool,
    /// print version; exit
    #[argh(switch, short = 'v')]
    pub(crate) version: bool,
    /// output format: text (default), json, or jsonl
    #[argh(option)]
    pub(crate) format: Option<OutputFormat>,
    /// include aggregate usage in JSON output only
    #[argh(switch)]
    pub(crate) metadata_output: bool,
    /// do not include aggregate usage (overrides config)
    #[argh(switch)]
    pub(crate) no_metadata_output: bool,
    /// tool output: off (default), call_only, all
    #[argh(option)]
    pub(crate) tool_output: Option<ToolOutputMode>,
    /// include model reasoning_content in output
    #[argh(switch)]
    pub(crate) thinking_output: bool,
    /// do not include model reasoning_content in output (overrides config)
    #[argh(switch)]
    pub(crate) no_thinking_output: bool,
    /// print the request that would be sent (endpoint, masked headers, body) and exit
    #[argh(switch)]
    pub(crate) print_request: bool,
    /// print the first request including pending input and exit (no writes, no network)
    #[argh(switch)]
    pub(crate) dry_run: bool,
    /// stream plain-text output incrementally (not with JSON output)
    #[argh(switch, short = 's')]
    pub(crate) stream: bool,
    /// do not stream output; print the result once at the end (overrides config)
    #[argh(switch)]
    pub(crate) no_stream: bool,
    /// enable shell tool calls (overrides enable_tools=false)
    #[argh(switch)]
    pub(crate) tools: bool,
    /// disable shell tool calls (pure text chat)
    #[argh(switch)]
    pub(crate) no_tools: bool,
    /// write this run's messages and repairs to the context file (default)
    #[argh(switch)]
    pub(crate) save: bool,
    /// do not write this run's messages or repairs to the context file
    #[argh(switch)]
    pub(crate) no_save: bool,
    /// color output: auto (default), always, never
    #[argh(option)]
    pub(crate) color: Option<ColorChoice>,
    /// input text or existing file path (joined with spaces)
    #[argh(positional)]
    pub(crate) message: Vec<String>,
}

impl Args {
    /// Tri-state stream override (`--stream` / `--no-stream`).
    pub(crate) fn stream_override(&self) -> Option<bool> {
        tri(self.stream, self.no_stream)
    }

    /// Tri-state reasoning-output override (`--thinking-output` / `--no-thinking-output`).
    pub(crate) fn thinking_override(&self) -> Option<bool> {
        tri(self.thinking_output, self.no_thinking_output)
    }

    /// Tri-state metadata-output override (`--metadata-output` / `--no-metadata-output`).
    pub(crate) fn metadata_override(&self) -> Option<bool> {
        tri(self.metadata_output, self.no_metadata_output)
    }

    /// Tri-state tools override (`--tools` / `--no-tools`).
    pub(crate) fn tools_override(&self) -> Option<bool> {
        tri(self.tools, self.no_tools)
    }

    /// Tri-state context-save override (`--save` / `--no-save`).
    pub(crate) fn save_override(&self) -> Option<bool> {
        tri(self.save, self.no_save)
    }

    /// First contradictory positive/negative flag pair, if any.
    pub(crate) fn flag_pair_conflict(&self) -> Option<(&'static str, &'static str)> {
        if self.stream && self.no_stream {
            Some(("--stream", "--no-stream"))
        } else if self.thinking_output && self.no_thinking_output {
            Some(("--thinking-output", "--no-thinking-output"))
        } else if self.metadata_output && self.no_metadata_output {
            Some(("--metadata-output", "--no-metadata-output"))
        } else if self.tools && self.no_tools {
            Some(("--tools", "--no-tools"))
        } else if self.save && self.no_save {
            Some(("--save", "--no-save"))
        } else {
            None
        }
    }
}

fn tri(on: bool, off: bool) -> Option<bool> {
    match (on, off) {
        (true, _) => Some(true),
        (false, true) => Some(false),
        (false, false) => None,
    }
}

/// Error carrying an exit code while keeping the exact CLI stderr message.
#[derive(Debug)]
pub(crate) struct UiError {
    pub(crate) exit: u8,
    pub(crate) message: String,
    /// Whether to print the short `Try 'gish --help' for usage.` hint after the error.
    pub(crate) hint: bool,
}

impl UiError {
    pub(crate) fn new(exit: u8, message: impl Into<String>) -> Self {
        Self {
            exit,
            message: message.into(),
            hint: false,
        }
    }

    /// Usage error (exit 2) that also prints the short help hint to stderr.
    pub(crate) fn usage(message: impl Into<String>) -> Self {
        Self {
            exit: 2,
            message: message.into(),
            hint: true,
        }
    }
}

/// Best-effort `--color` lookup for styling argument-parse errors.
pub(crate) fn prescan_color_choice(argv: &[String]) -> ColorChoice {
    let mut choice = ColorChoice::Auto;
    let mut iter = argv.iter();
    while let Some(arg) = iter.next() {
        if arg == "--" {
            break;
        }
        let raw = if arg == "--color" {
            match iter.next() {
                Some(value) => value.as_str(),
                None => break,
            }
        } else if let Some(value) = arg.strip_prefix("--color=") {
            value
        } else {
            continue;
        };
        if let Ok(parsed) = raw.parse::<ColorChoice>() {
            choice = parsed;
        }
    }
    choice
}

/// Default help width when `COLUMNS` is unset or invalid.
const HELP_WIDTH: usize = 80;
/// Minimum width accepted from `COLUMNS` before falling back to the default.
const HELP_WIDTH_MIN: usize = 40;
/// Base indentation of option rows.
const HELP_INDENT: usize = 2;
/// Gap after the longest option spec (Unix-style aligned columns).
const HELP_GAP: usize = 2;
/// Minimum description width to use the aligned two-column layout.
const HELP_MIN_DESC: usize = 30;

const HELP_INTRO: &str = "A Unix-philosophy agent harness: one editable JSONL file is the conversation state, one shell tool is the model's only capability, and stdout carries only the requested output (the final answer by default); diagnostics go to stderr.";

const HELP_USAGE: &[&str] = &[
    "gish [OPTIONS] [MESSAGE...]",
    "gish --init [OPTIONS] [PROMPT...]",
];

struct HelpItem {
    spec: &'static str,
    desc: &'static str,
}

struct HelpSection {
    title: &'static str,
    items: &'static [HelpItem],
}

const HELP_SECTIONS: &[HelpSection] = &[
    HelpSection {
        title: "Conversation",
        items: &[
            HelpItem {
                spec: "MESSAGE...",
                desc: "Text or file path (system prompt with --init)",
            },
            HelpItem {
                spec: "-c, --context <PATH>",
                desc: "JSONL context file (default: gish.jsonl)",
            },
            HelpItem {
                spec: "--input <TEXT|PATH>",
                desc: "Same as MESSAGE...",
            },
            HelpItem {
                spec: "--tools / -nt, --no-tools",
                desc: "Enable / disable shell tool calls",
            },
            HelpItem {
                spec: "--[no-]save",
                desc: "Write messages and repairs to the context file",
            },
        ],
    },
    HelpSection {
        title: "Setup",
        items: &[
            HelpItem {
                spec: "-f, --config <PATH>",
                desc: "Config file (default: nearest gish.toml)",
            },
            HelpItem {
                spec: "-i, --init",
                desc: "Create context/config templates from PROMPT/stdin; exit",
            },
            HelpItem {
                spec: "--obfuscate-key",
                desc: "Obfuscate plaintext api_key in config; exit",
            },
        ],
    },
    HelpSection {
        title: "Output",
        items: &[
            HelpItem {
                spec: "--format <FMT>",
                desc: "Output format: text (default), json, jsonl",
            },
            HelpItem {
                spec: "-s, --stream / --no-stream",
                desc: "Stream plain-text output (not with json/jsonl)",
            },
            HelpItem {
                spec: "--[no-]thinking-output",
                desc: "Include reasoning_content in output",
            },
            HelpItem {
                spec: "--[no-]metadata-output",
                desc: "Include aggregate usage in JSON output",
            },
            HelpItem {
                spec: "--tool-output <MODE>",
                desc: "Tool output: off (default), call_only, all",
            },
            HelpItem {
                spec: "--color <MODE>",
                desc: "Color: auto (default), always, never",
            },
        ],
    },
    HelpSection {
        title: "Preview",
        items: &[
            HelpItem {
                spec: "--print-request",
                desc: "Print the request and exit (no network)",
            },
            HelpItem {
                spec: "--dry-run",
                desc: "Print first request with input; no writes/network",
            },
        ],
    },
    HelpSection {
        title: "Info",
        items: &[
            HelpItem {
                spec: "-v, --version",
                desc: "Print version; exit",
            },
            HelpItem {
                spec: "-h, --help",
                desc: "Print this help; exit",
            },
        ],
    },
];

const HELP_NOTES: &[&str] = &[
    "stdin is read when MESSAGE and --input are absent (system prompt with --init).",
    "Options may appear anywhere; use -- for a message starting with -.",
];

/// Effective help width: `COLUMNS` when it is a sane integer, otherwise 80.
fn help_width() -> usize {
    std::env::var("COLUMNS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|w| *w >= HELP_WIDTH_MIN)
        .unwrap_or(HELP_WIDTH)
}

/// Greedy word wrap to `width` columns; a single overlong word stays intact.
fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;
    for word in text.split_whitespace() {
        let word_len = word.chars().count();
        if current.is_empty() {
            current.push_str(word);
            current_len = word_len;
        } else if current_len + 1 + word_len <= width {
            current.push(' ');
            current.push_str(word);
            current_len += 1 + word_len;
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
            current_len = word_len;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Render the full help text for `width` columns.
///
/// Option rows follow the Unix two-column convention: descriptions start at a
/// common column just two spaces after the longest spec, and wrapped
/// continuation lines align with the description. When the remaining
/// description width would drop below `HELP_MIN_DESC`, the layout falls back to
/// one row per spec followed by an indented description.
pub(crate) fn render_help(width: usize) -> String {
    let width = width.max(HELP_WIDTH_MIN);
    let max_spec = HELP_SECTIONS
        .iter()
        .flat_map(|section| section.items)
        .map(|item| item.spec.chars().count())
        .max()
        .unwrap_or(0);
    let aligned_col = HELP_INDENT + max_spec + HELP_GAP;
    // Full-width aligned columns when there is room; otherwise narrow the
    // description column to half the width and let overlong specs wrap onto
    // their own row.
    let desc_col = if aligned_col + HELP_MIN_DESC <= width {
        aligned_col
    } else {
        aligned_col.min((width / 2).max(HELP_INDENT + HELP_GAP + 4))
    };

    let mut out = String::new();
    for line in wrap_words(HELP_INTRO, width) {
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str("\nUsage:\n");
    for usage in HELP_USAGE {
        out.push_str(&format!("{}{}\n", " ".repeat(HELP_INDENT), usage));
    }
    for section in HELP_SECTIONS {
        out.push('\n');
        out.push_str(section.title);
        out.push_str(":\n");
        for item in section.items {
            let spec_len = item.spec.chars().count();
            if HELP_INDENT + spec_len + HELP_GAP <= desc_col {
                let desc_width = width - desc_col;
                let mut lines = wrap_words(item.desc, desc_width).into_iter();
                let pad = desc_col - HELP_INDENT - spec_len;
                out.push_str(&" ".repeat(HELP_INDENT));
                out.push_str(item.spec);
                out.push_str(&" ".repeat(pad));
                out.push_str(&lines.next().unwrap_or_default());
                out.push('\n');
                let continuation = " ".repeat(desc_col);
                for line in lines {
                    out.push_str(&continuation);
                    out.push_str(&line);
                    out.push('\n');
                }
            } else {
                let desc_indent = HELP_INDENT + 2;
                out.push_str(&" ".repeat(HELP_INDENT));
                out.push_str(item.spec);
                out.push('\n');
                for line in wrap_words(item.desc, width.saturating_sub(desc_indent)) {
                    out.push_str(&" ".repeat(desc_indent));
                    out.push_str(&line);
                    out.push('\n');
                }
            }
        }
    }
    out.push('\n');
    for note in HELP_NOTES {
        for line in wrap_words(note, width) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

pub(crate) fn help_text() -> String {
    render_help(help_width())
}

pub(crate) fn print_help() {
    print!("{}", help_text());
}

/// Return the first option that cannot be combined with `--init`, if any.
pub(crate) fn init_conflict(args: &Args) -> Option<&'static str> {
    if args.version {
        return Some("--version");
    }
    if args.obfuscate_key {
        return Some("--obfuscate-key");
    }
    if args.input.is_some() {
        return Some("--input");
    }
    if args.format.is_some() {
        return Some("--format");
    }
    if args.stream || args.no_stream {
        return Some(if args.stream {
            "--stream"
        } else {
            "--no-stream"
        });
    }
    if args.tool_output.is_some() {
        return Some("--tool-output");
    }
    if args.thinking_output || args.no_thinking_output {
        return Some(if args.thinking_output {
            "--thinking-output"
        } else {
            "--no-thinking-output"
        });
    }
    if args.metadata_output || args.no_metadata_output {
        return Some(if args.metadata_output {
            "--metadata-output"
        } else {
            "--no-metadata-output"
        });
    }
    if args.tools || args.no_tools {
        return Some(if args.tools { "--tools" } else { "--no-tools" });
    }
    if args.save || args.no_save {
        return Some(if args.save { "--save" } else { "--no-save" });
    }
    if args.print_request {
        return Some("--print-request");
    }
    if args.dry_run {
        return Some("--dry-run");
    }
    None
}

/// Return the first option that cannot be combined with `--obfuscate-key`.
pub(crate) fn obfuscate_conflict(args: &Args) -> Option<&'static str> {
    if args.init {
        return Some("--init");
    }
    if args.version {
        return Some("--version");
    }
    if args.input.is_some() {
        return Some("--input");
    }
    if args.format.is_some() {
        return Some("--format");
    }
    if args.stream || args.no_stream {
        return Some(if args.stream {
            "--stream"
        } else {
            "--no-stream"
        });
    }
    if args.tool_output.is_some() {
        return Some("--tool-output");
    }
    if args.thinking_output || args.no_thinking_output {
        return Some(if args.thinking_output {
            "--thinking-output"
        } else {
            "--no-thinking-output"
        });
    }
    if args.metadata_output || args.no_metadata_output {
        return Some(if args.metadata_output {
            "--metadata-output"
        } else {
            "--no-metadata-output"
        });
    }
    if args.tools || args.no_tools {
        return Some(if args.tools { "--tools" } else { "--no-tools" });
    }
    if args.save || args.no_save {
        return Some(if args.save { "--save" } else { "--no-save" });
    }
    if args.print_request {
        return Some("--print-request");
    }
    if args.dry_run {
        return Some("--dry-run");
    }
    if !args.message.is_empty() {
        return Some("MESSAGE");
    }
    None
}

/// Return the first option that cannot be combined with `--print-request`.
pub(crate) fn print_request_conflict(args: &Args) -> Option<&'static str> {
    if args.init {
        return Some("--init");
    }
    if args.version {
        return Some("--version");
    }
    if args.obfuscate_key {
        return Some("--obfuscate-key");
    }
    if args.format.is_some() {
        return Some("--format");
    }
    if args.stream || args.no_stream {
        return Some(if args.stream {
            "--stream"
        } else {
            "--no-stream"
        });
    }
    if args.metadata_output || args.no_metadata_output {
        return Some(if args.metadata_output {
            "--metadata-output"
        } else {
            "--no-metadata-output"
        });
    }
    if args.tool_output.is_some() {
        return Some("--tool-output");
    }
    if args.thinking_output || args.no_thinking_output {
        return Some(if args.thinking_output {
            "--thinking-output"
        } else {
            "--no-thinking-output"
        });
    }
    if args.input.is_some() {
        return Some("--input");
    }
    if !args.message.is_empty() {
        return Some("MESSAGE");
    }
    if args.dry_run {
        return Some("--dry-run");
    }
    None
}

/// Return the first option that cannot be combined with `--dry-run`.
pub(crate) fn dry_run_conflict(args: &Args) -> Option<&'static str> {
    if args.init {
        return Some("--init");
    }
    if args.version {
        return Some("--version");
    }
    if args.obfuscate_key {
        return Some("--obfuscate-key");
    }
    if args.format.is_some() {
        return Some("--format");
    }
    if args.stream || args.no_stream {
        return Some(if args.stream {
            "--stream"
        } else {
            "--no-stream"
        });
    }
    if args.metadata_output || args.no_metadata_output {
        return Some(if args.metadata_output {
            "--metadata-output"
        } else {
            "--no-metadata-output"
        });
    }
    if args.tool_output.is_some() {
        return Some("--tool-output");
    }
    if args.thinking_output || args.no_thinking_output {
        return Some(if args.thinking_output {
            "--thinking-output"
        } else {
            "--no-thinking-output"
        });
    }
    if args.print_request {
        return Some("--print-request");
    }
    None
}

/// Return the first option that cannot be combined with `--stream` / `--no-stream`.
pub(crate) fn stream_conflict(args: &Args) -> Option<&'static str> {
    if args.init {
        return Some("--init");
    }
    if args.version {
        return Some("--version");
    }
    if args.obfuscate_key {
        return Some("--obfuscate-key");
    }
    if args.print_request {
        return Some("--print-request");
    }
    if args.dry_run {
        return Some("--dry-run");
    }
    None
}

/// Return the first action mode that cannot be combined with `--format`.
pub(crate) fn format_conflict(args: &Args) -> Option<&'static str> {
    if args.init {
        Some("--init")
    } else if args.version {
        Some("--version")
    } else if args.obfuscate_key {
        Some("--obfuscate-key")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Column where the description starts on the line containing `spec`.
    fn desc_column(text: &str, spec: &str) -> usize {
        let line = text
            .lines()
            .find(|line| line.trim_start().starts_with(spec))
            .unwrap_or_else(|| panic!("missing spec {spec}"));
        let spec_end = line.find(spec).unwrap() + spec.chars().count();
        spec_end + line[spec_end..].chars().take_while(|c| *c == ' ').count()
    }

    #[test]
    fn render_help_80_aligns_descriptions_after_longest_spec_plus_two() {
        let text = render_help(80);
        for line in text.lines() {
            assert!(line.chars().count() <= 80, "line too long: {line:?}");
        }
        // Longest spec is 26 columns wide (-s, --stream / --no-stream);
        // 2 indent + 26 + 2 gap = column 30 for every description.
        let col = desc_column(&text, "-s, --stream / --no-stream");
        assert_eq!(col, 30, "{text}");
        for spec in [
            "-s, --stream / --no-stream",
            "--tools / -nt, --no-tools",
            "--format <FMT>",
            "--[no-]save",
            "--[no-]thinking-output",
            "-c, --context <PATH>",
            "-h, --help",
            "--dry-run",
            "--print-request",
        ] {
            assert_eq!(desc_column(&text, spec), col, "spec {spec} misaligned");
        }
        // The longest spec has exactly two spaces before its description.
        assert!(text.contains("-s, --stream / --no-stream  Stream plain-text output"));
        assert!(!text.contains("-s, --stream / --no-stream   Stream"));
        assert!(text.contains("Conversation:"));
        // Sections appear in the expected order.
        let order = ["Conversation:", "Setup:", "Output:", "Preview:", "Info:"];
        let mut last = 0;
        for title in order {
            let pos = text
                .find(title)
                .unwrap_or_else(|| panic!("missing {title}"));
            assert!(pos >= last, "{title} out of order");
            last = pos;
        }
    }

    #[test]
    fn render_help_wraps_to_narrow_widths() {
        for width in [40, 48, 60, 70] {
            let text = render_help(width);
            for line in text.lines() {
                assert!(
                    line.chars().count() <= width,
                    "width {width}: line too long: {line:?}"
                );
            }
            assert!(text.contains("Conversation:"));
            assert!(text.contains("--[no-]save"));
        }
    }

    #[test]
    fn render_help_keeps_desc_alignment_until_fallback() {
        // 60 columns still uses the aligned layout (30 + 30 <= 60).
        let medium = render_help(60);
        assert_eq!(desc_column(&medium, "--[no-]save"), 30);
        assert_eq!(desc_column(&medium, "-h, --help"), 30);
        // 50 columns narrows the description column to half the width (25):
        // short specs still align, long specs get their own row.
        let fifty = render_help(50);
        assert_eq!(desc_column(&fifty, "MESSAGE..."), 25);
        assert_eq!(desc_column(&fifty, "--[no-]save"), 25);
        assert!(
            fifty.contains("\n  --tools / -nt, --no-tools\n    Enable / disable"),
            "{fifty}"
        );
        // 40 columns narrows the column to 20; very long specs get their own row
        // and descriptions are indented four spaces.
        let narrow = render_help(40);
        assert!(
            narrow.contains("\n  --[no-]thinking-output\n    Include reasoning_content"),
            "{narrow}"
        );
        assert!(
            narrow.contains("\n  --tools / -nt, --no-tools\n    Enable / disable"),
            "{narrow}"
        );
        assert_eq!(desc_column(&narrow, "-h, --help"), 20);
        assert_eq!(desc_column(&narrow, "MESSAGE..."), 20);
    }
}
