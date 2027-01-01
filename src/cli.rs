//! CLI argument definitions, help text, and conflict rules.

use std::path::PathBuf;

use argh::FromArgs;

use crate::config::{ColorChoice, ToolOutputMode};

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
    /// output one JSON object instead of text
    #[argh(switch, short = 'j')]
    pub(crate) json: bool,
    /// include aggregate usage in JSON output only
    #[argh(switch)]
    pub(crate) show_metadata: bool,
    /// tool output: off (default), call_only, all
    #[argh(option)]
    pub(crate) show_tools: Option<ToolOutputMode>,
    /// include model reasoning_content in output
    #[argh(switch)]
    pub(crate) show_thinking: bool,
    /// print the request that would be sent (endpoint, masked headers, body) and exit
    #[argh(switch)]
    pub(crate) print_request: bool,
    /// print the first request including pending input and exit (no writes, no network)
    #[argh(switch)]
    pub(crate) dry_run: bool,
    /// stream plain-text output incrementally (not with JSON output)
    #[argh(switch)]
    pub(crate) stream: bool,
    /// disable shell tool calls (pure text chat)
    #[argh(switch)]
    pub(crate) no_tools: bool,
    /// color output: auto (default), always, never
    #[argh(option)]
    pub(crate) color: Option<ColorChoice>,
    /// input text or existing file path (joined with spaces)
    #[argh(positional)]
    pub(crate) message: Vec<String>,
}

/// Error carrying an exit code while keeping the exact CLI stderr message.
#[derive(Debug)]
pub(crate) struct UiError {
    pub(crate) exit: u8,
    pub(crate) message: String,
    /// Whether to print the full help text to stderr after the error message.
    pub(crate) help: bool,
}

impl UiError {
    pub(crate) fn new(exit: u8, message: impl Into<String>) -> Self {
        Self {
            exit,
            message: message.into(),
            help: false,
        }
    }

    /// Usage error (exit 2) that also prints the full help text to stderr.
    pub(crate) fn usage(message: impl Into<String>) -> Self {
        Self {
            exit: 2,
            message: message.into(),
            help: true,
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

Input:
  MESSAGE...                Text or existing file path; with --init, the system prompt
  --input <TEXT|PATH>       Same as MESSAGE...

Files:
  -c, --context <PATH>      JSONL conversation file (default: gish.jsonl)
  -f, --config <PATH>       TOML config file (default: nearest gish.toml)
  -i, --init                Create context and config templates from PROMPT/stdin; exit
  --obfuscate-key           Obfuscate plaintext api_key in its config file; exit

Tools:
  -nt, --no-tools           Disable shell tool calls (pure text chat)

Output:
  -j, --json                Print one JSON object instead of text
  --show-tools <MODE>       Tool output: off (default), call_only, all
  --show-thinking           Include model reasoning in output
  --show-metadata           Include aggregate usage in JSON output only
  --print-request           Print the request that would be sent and exit (no network)
  --dry-run                 Print the first request including pending input; no writes/network
  --stream                  Stream plain-text output incrementally (not with JSON)
  --color <MODE>            Color: auto (default), always, never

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

/// Print the full help text to stderr (used after usage errors and `--init` hints).
pub(crate) fn eprint_help() {
    eprint!("{}", help_text());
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
    if args.show_tools.is_some() {
        return Some("--show-tools");
    }
    if args.show_thinking {
        return Some("--show-thinking");
    }
    if args.show_metadata {
        return Some("--show-metadata");
    }
    if args.no_tools {
        return Some("--no-tools");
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
    if args.show_tools.is_some() {
        return Some("--show-tools");
    }
    if args.show_thinking {
        return Some("--show-thinking");
    }
    if args.show_metadata {
        return Some("--show-metadata");
    }
    if args.no_tools {
        return Some("--no-tools");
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
    if args.json {
        return Some("--json");
    }
    if args.show_metadata {
        return Some("--show-metadata");
    }
    if args.show_tools.is_some() {
        return Some("--show-tools");
    }
    if args.show_thinking {
        return Some("--show-thinking");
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
    if args.json {
        return Some("--json");
    }
    if args.show_metadata {
        return Some("--show-metadata");
    }
    if args.show_tools.is_some() {
        return Some("--show-tools");
    }
    if args.show_thinking {
        return Some("--show-thinking");
    }
    if args.print_request {
        return Some("--print-request");
    }
    None
}

/// Return the first option that cannot be combined with `--stream` (conflicts
/// with JSON output and the non-run action/preview modes).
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
    if args.json {
        return Some("--json");
    }
    if args.show_metadata {
        return Some("--show-metadata");
    }
    if args.print_request {
        return Some("--print-request");
    }
    if args.dry_run {
        return Some("--dry-run");
    }
    None
}
