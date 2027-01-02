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

pub(crate) fn help_text() -> &'static str {
    "A Unix-philosophy agent harness: one editable JSONL file is the conversation
state, one shell tool is the model's only capability, and stdout carries only
the requested output (the final answer by default); diagnostics go to stderr.

Usage:
  gish [OPTIONS] [MESSAGE...]
  gish --init [OPTIONS] [PROMPT...]

Conversation:
  MESSAGE...                Text or existing file path; with --init, the system prompt
  -c, --context <PATH>      JSONL conversation file (default: gish.jsonl)
  --input <TEXT|PATH>       Same as MESSAGE...
  --tools / -nt, --no-tools Enable / disable shell tool calls
  --save / --no-save        Write this run's messages and repairs to the context file

Setup:
  -f, --config <PATH>       TOML config file (default: nearest gish.toml)
  -i, --init                Create context and config templates from PROMPT/stdin; exit
  --obfuscate-key           Obfuscate plaintext api_key in its config file; exit

Output:
  --format <text|json|jsonl>
                            Output format (default text)
  -s, --stream / --no-stream
                            Stream plain-text output incrementally (not with json/jsonl)
  --thinking-output / --no-thinking-output
                            Include model reasoning_content in output
  --metadata-output / --no-metadata-output
                            Include aggregate usage in JSON output only
  --tool-output <MODE>      Tool output: off (default), call_only, all
  --color <MODE>            Color: auto (default), always, never

Preview:
  --print-request           Print the request that would be sent and exit (no network)
  --dry-run                 Print the first request incl. input; no writes/network

Info:
  -v, --version             Print version; exit
  -h, --help                Print this help; exit

stdin is read when MESSAGE and --input are absent (with --init, as the system prompt).
Options may come before or after MESSAGE; use -- before a message starting with -.
"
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
