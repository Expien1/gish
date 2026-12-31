//! gish: single-command terminal agent harness.

mod config;
mod context;
mod provider;
mod secret;
mod shell;
mod style;
mod types;

#[path = "loop.rs"]
mod agent_loop;

use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use argh::FromArgs;
use serde_json::{Map, Value};

use crate::agent_loop::{JsonCollector, OutputOptions};
use crate::config::{Config, OutputFormat, ToolOutputMode};
use crate::provider::ProviderError;
use crate::provider::openai_compat::OpenAiCompat;
use crate::shell::ShellKind;
use crate::style::{BOLD_RED, ColorChoice, DIM, Styler, YELLOW};
use crate::types::Message;

/// Default context file name when `--context` is not given.
const DEFAULT_CONTEXT_FILE: &str = "gish.jsonl";

/// gish - single-command terminal agent harness
#[derive(FromArgs)]
struct Args {
    /// context JSONL file (default: gish.jsonl)
    #[argh(option, short = 'c')]
    context: Option<PathBuf>,
    /// config TOML file (default: nearest gish.toml, then user config)
    #[argh(option, short = 'f')]
    config: Option<PathBuf>,
    /// input text or existing file path (same as MESSAGE; no short form)
    #[argh(option)]
    input: Option<String>,
    /// create gish.jsonl and gish.toml templates; exit
    #[argh(switch, short = 'i')]
    init: bool,
    /// obfuscate a plaintext api_key in its config file and exit
    #[argh(switch)]
    obfuscate_key: bool,
    /// print version; exit
    #[argh(switch, short = 'v')]
    version: bool,
    /// output one JSON object instead of text
    #[argh(switch, short = 'j')]
    json: bool,
    /// include aggregate usage in JSON output only
    #[argh(switch)]
    show_metadata: bool,
    /// tool output: off (default), call_only, all
    #[argh(option)]
    show_tools: Option<ToolOutputMode>,
    /// include model reasoning_content in output
    #[argh(switch)]
    show_thinking: bool,
    /// disable shell tool calls (pure text chat)
    #[argh(switch)]
    no_tools: bool,
    /// color output: auto (default), always, never
    #[argh(option)]
    color: Option<ColorChoice>,
    /// input text or existing file path (joined with spaces)
    #[argh(positional)]
    message: Vec<String>,
}

/// Error carrying an exit code while keeping the exact CLI stderr message.
#[derive(Debug)]
struct UiError {
    exit: u8,
    message: String,
}

impl UiError {
    fn new(exit: u8, message: impl Into<String>) -> Self {
        Self {
            exit,
            message: message.into(),
        }
    }
}

/// Best-effort `--color` lookup for styling argument-parse errors.
fn prescan_color_choice(argv: &[String]) -> ColorChoice {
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

fn print_help() {
    print!(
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
  -i, --init                Create context and config templates using PROMPT/stdin (default prompt if absent); exit
  --obfuscate-key           Obfuscate plaintext api_key in its config file; exit

Tools:
  -nt, --no-tools           Disable shell tool calls (pure text chat)

Output:
  -j, --json                Print one JSON object instead of text
  --show-tools <MODE>       Tool output: off (default), call_only, all
  --show-thinking           Include model reasoning in output
  --show-metadata           Include aggregate usage in JSON output only
  --color <MODE>            Color: auto (default), always, never

Info:
  -v, --version             Print version; exit
  -h, --help                Print this help; exit

stdin is read when MESSAGE and --input are absent (with --init, as the system prompt).
Options may come before or after MESSAGE; use -- before a message starting with -.
"
    );
}

fn fail(err: UiError, style: &Styler) -> ExitCode {
    eprintln!(
        "{}",
        style.paint_stderr(BOLD_RED, &format!("gish: {}", err.message))
    );
    ExitCode::from(err.exit)
}

fn main() -> ExitCode {
    let mut argv: Vec<String> = std::env::args().collect();
    let program = if argv.is_empty() {
        "gish".to_string()
    } else {
        argv.remove(0)
    };
    let wants_help = argv
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "-h" || arg == "--help");
    if wants_help {
        print_help();
        return ExitCode::SUCCESS;
    }
    // argh short flags are single-character; translate the `-nt` alias before parsing.
    let mut after_double_dash = false;
    for arg in &mut argv {
        if arg == "--" {
            after_double_dash = true;
        } else if !after_double_dash && arg == "-nt" {
            *arg = "--no-tools".to_string();
        }
    }
    let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let args = match Args::from_args(&[program.as_str()], &arg_refs) {
        Ok(a) => a,
        Err(exit) => {
            if exit.status.is_ok() {
                print!("{}", exit.output);
                return ExitCode::SUCCESS;
            }
            let style = Styler::new(prescan_color_choice(&argv));
            let first = exit.output.lines().next().unwrap_or("invalid arguments");
            eprintln!(
                "{}",
                style.paint_stderr(BOLD_RED, &format!("gish: {first}"))
            );
            eprintln!(
                "{}",
                style.paint_stderr(DIM, "Try 'gish --help' for usage.")
            );
            return ExitCode::from(2);
        }
    };
    let mut style = Styler::new(args.color.unwrap_or(ColorChoice::Auto));

    if args.json && (args.init || args.version || args.obfuscate_key) {
        return fail(
            UiError::new(
                2,
                "--json cannot be combined with --init, --version, or --obfuscate-key",
            ),
            &style,
        );
    }

    if args.init
        && let Some(option) = init_conflict(&args)
    {
        return fail(
            UiError::new(2, format!("{option} cannot be combined with --init")),
            &style,
        );
    }

    if args.obfuscate_key
        && let Some(option) = obfuscate_conflict(&args)
    {
        return fail(
            UiError::new(
                2,
                format!("{option} cannot be combined with --obfuscate-key"),
            ),
            &style,
        );
    }

    if args.version {
        println!("gish {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    let context_path = args
        .context
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_CONTEXT_FILE));

    if args.init {
        if context_path.exists() {
            eprintln!(
                "{}",
                style.paint_stderr(
                    BOLD_RED,
                    &format!(
                        "gish: {} already exists; not overwriting",
                        context_path.display()
                    )
                )
            );
            return ExitCode::from(2);
        }
        let system_prompt = match gather_init_prompt(&args) {
            Ok(text) => text,
            Err(err) => return fail(err, &style),
        };
        if let Err(e) = context::init(&context_path, &system_prompt) {
            eprintln!("{}", style.paint_stderr(BOLD_RED, &format!("gish: {e}")));
            return ExitCode::from(1);
        }
        eprintln!("gish: created {}", context_path.display());
        let config_path = args
            .config
            .clone()
            .unwrap_or_else(|| PathBuf::from(config::DEFAULT_CONFIG_FILE));
        let detected = shell::resolve(None)
            .ok()
            .map(|s| s.path.to_string_lossy().into_owned());
        return match config::write_init_template(&config_path, detected.as_deref()) {
            Ok(true) => {
                eprintln!(
                    "gish: created {} (template; uncomment and set [provider] api_key)",
                    config_path.display()
                );
                eprintln!("gish: next: gish \"your task\"    (see `gish --help`)");
                ExitCode::SUCCESS
            }
            Ok(false) => {
                eprintln!(
                    "{}",
                    style.paint_stderr(
                        YELLOW,
                        &format!(
                            "gish: {} already exists; left unchanged",
                            config_path.display()
                        )
                    )
                );
                eprintln!(
                    "gish: next: ensure [provider] api_key is set in {}, then run: gish \"your task\" (see `gish --help`)",
                    config_path.display()
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}", style.paint_stderr(BOLD_RED, &format!("gish: {e}")));
                ExitCode::from(1)
            }
        };
    }

    if args.obfuscate_key {
        return obfuscate_key(args.config.as_deref(), &style);
    }

    let mut loaded_cfg = match config::resolve(args.config.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            return fail(
                UiError::new(2, format!("invalid configuration: {e}")),
                &style,
            );
        }
    };
    if args.no_tools {
        loaded_cfg.config.runtime.enable_tools = false;
    }
    let cfg = &loaded_cfg.config;
    style = Styler::new(args.color.unwrap_or(cfg.output.color));

    if !context_path.is_file() {
        return fail(
            UiError::new(
                2,
                format!(
                    "context file not found: {}; run `gish --init` (or `gish --init -c <path>`) first",
                    context_path.display()
                ),
            ),
            &style,
        );
    }

    let output = OutputOptions {
        json: args.json || cfg.output.format == OutputFormat::Json,
        tools: args.show_tools.unwrap_or(cfg.output.tools),
        thinking: args.show_thinking || cfg.output.thinking,
        style,
    };
    let metadata = args.show_metadata || cfg.output.metadata;
    if metadata && !output.json {
        return fail(
            UiError::new(
                2,
                "--show-metadata requires JSON output (--json or [output] format = \"json\")",
            ),
            &style,
        );
    }

    match gather_input(&args) {
        Ok(Some(text)) => run_with_new_input(&context_path, &loaded_cfg, &text, output, metadata),
        Ok(None) => run_with_pending_input(&context_path, &loaded_cfg, output, metadata),
        Err(err) => fail(err, &style),
    }
}

/// Return the first option that cannot be combined with `--init`, if any.
fn init_conflict(args: &Args) -> Option<&'static str> {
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
fn obfuscate_conflict(args: &Args) -> Option<&'static str> {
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

/// Obfuscate a plaintext `api_key` in the config file that supplies it and exit.
fn obfuscate_key(config_file: Option<&Path>, style: &Styler) -> ExitCode {
    let loaded = match config::resolve(config_file) {
        Ok(c) => c,
        Err(e) => {
            return fail(
                UiError::new(2, format!("invalid configuration: {e}")),
                style,
            );
        }
    };
    let Some(raw) = loaded
        .config
        .provider
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    else {
        return fail(UiError::new(2, "api_key not set in config"), style);
    };
    let Some(source) = &loaded.api_key_source else {
        return fail(UiError::new(2, "api_key not set in config"), style);
    };
    let machine = match secret::machine_id() {
        Ok(m) => m,
        Err(e) => return fail(UiError::new(2, e), style),
    };
    if secret::is_obfuscated(raw) {
        if let Err(e) = secret::deobfuscate(raw, &machine) {
            return fail(UiError::new(2, e), style);
        }
        eprintln!(
            "gish: api_key in {} is already obfuscated; unchanged",
            source.display()
        );
        return ExitCode::SUCCESS;
    }
    let stored = secret::obfuscate(raw, &machine);
    if let Err(e) = config::write_api_key(source, &stored) {
        return fail(UiError::new(1, e), style);
    }
    eprintln!("gish: obfuscated api_key in {}", source.display());
    ExitCode::SUCCESS
}

/// Resolve the `--init` system prompt from positional text/file or stdin,
/// falling back to [`context::INIT_SYSTEM_PROMPT`].
fn gather_init_prompt(args: &Args) -> Result<String, UiError> {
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
fn strip_bom(text: String) -> String {
    match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_string(),
        None => text,
    }
}

/// Resolve an input argument: an existing file path is read as text, otherwise
/// the argument itself is literal message text.
fn resolve_input_arg(raw: &str) -> Result<String, UiError> {
    let path = Path::new(raw);
    if path.is_file() {
        std::fs::read_to_string(path)
            .map_err(|e| UiError::new(1, format!("cannot read {}: {e}", path.display())))
    } else {
        Ok(raw.to_string())
    }
}

/// Collect text from `--input`, positional args, or piped stdin.
fn gather_input(args: &Args) -> Result<Option<String>, UiError> {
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

fn resolve_shell_and_persist(
    loaded: &config::LoadedConfig,
    style: &Styler,
) -> Result<ShellKind, UiError> {
    let configured = loaded
        .config
        .runtime
        .shell
        .as_deref()
        .map(|p| p.to_string_lossy().into_owned());
    let shell = shell::resolve(configured.as_deref())
        .map_err(|e| UiError::new(2, format!("invalid configuration: {e}")))?;
    let resolved_str = shell.path.to_string_lossy().into_owned();
    let needs_write = match &loaded.config.runtime.shell {
        Some(existing) => existing.as_path() != shell.path.as_path(),
        None => true,
    };
    if needs_write
        && let Some(path) = &loaded.source_file
        && let Err(e) = config::write_shell_setting(path, &resolved_str)
    {
        eprintln!(
            "{}",
            style.paint_stderr(
                YELLOW,
                &format!(
                    "gish: could not persist shell path to {}: {e}",
                    path.display()
                )
            )
        );
    }
    Ok(shell)
}

fn run_with_new_input(
    context_path: &Path,
    loaded: &config::LoadedConfig,
    text: &str,
    output: OutputOptions,
    metadata: bool,
) -> ExitCode {
    let cfg = &loaded.config;
    let api_key = match require_api_key(loaded, &output.style) {
        Ok(Some(k)) => k,
        Ok(None) => return fail(UiError::new(2, "api_key not set in config"), &output.style),
        Err(err) => return fail(err, &output.style),
    };
    let shell = match resolve_shell_and_persist(loaded, &output.style) {
        Ok(s) => s,
        Err(err) => return fail(err, &output.style),
    };
    if let Err(e) = context::append(context_path, &Message::user(text)) {
        return fail(UiError::new(1, e), &output.style);
    }
    run_agent(context_path, cfg, &shell, api_key, output, metadata)
}

fn run_with_pending_input(
    context_path: &Path,
    loaded: &config::LoadedConfig,
    output: OutputOptions,
    metadata: bool,
) -> ExitCode {
    let cfg = &loaded.config;
    let loaded_ctx = match context::load(
        context_path,
        &context::Repair {
            invalid_lines: cfg.repair.invalid_lines,
            tool_pairing: cfg.repair.tool_pairing,
        },
    ) {
        Ok(l) => l,
        Err(e) => return fail(UiError::new(1, e), &output.style),
    };
    for warning in &loaded_ctx.warnings {
        eprintln!(
            "{}",
            output
                .style
                .paint_stderr(YELLOW, &format!("gish: {warning}"))
        );
    }
    let pending = loaded_ctx
        .messages
        .last()
        .map(|m| m.role == "user")
        .unwrap_or(false);
    if !pending {
        eprintln!(
            "gish: no pending user input. Append a user message to the context file, or provide input via --input, positional argument, or stdin."
        );
        if output.json {
            print_json_output(&JsonCollector::default(), metadata);
        }
        return ExitCode::SUCCESS;
    }
    let api_key = match require_api_key(loaded, &output.style) {
        Ok(Some(k)) => k,
        Ok(None) => return fail(UiError::new(2, "api_key not set in config"), &output.style),
        Err(err) => return fail(err, &output.style),
    };
    let shell = match resolve_shell_and_persist(loaded, &output.style) {
        Ok(s) => s,
        Err(err) => return fail(err, &output.style),
    };
    run_agent(context_path, cfg, &shell, api_key, output, metadata)
}

/// Resolve the usable plaintext API key: decrypt obfuscated values, or
/// obfuscate a plaintext key and write it back to its config file when
/// `[runtime] obfuscate_api_key` is enabled. `Ok(None)` means no key is set.
fn require_api_key(
    loaded: &config::LoadedConfig,
    style: &Styler,
) -> Result<Option<String>, UiError> {
    let cfg = &loaded.config;
    let Some(raw) = cfg
        .provider
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    else {
        return Ok(None);
    };
    if secret::is_obfuscated(raw) {
        let machine = secret::machine_id().map_err(|e| UiError::new(2, e))?;
        let key = secret::deobfuscate(raw, &machine).map_err(|e| UiError::new(2, e))?;
        return Ok(Some(key));
    }
    if cfg.runtime.obfuscate_api_key
        && let Some(source) = &loaded.api_key_source
    {
        match secret::machine_id() {
            Ok(machine) => {
                let stored = secret::obfuscate(raw, &machine);
                if let Err(e) = config::write_api_key(source, &stored) {
                    eprintln!(
                        "{}",
                        style.paint_stderr(
                            YELLOW,
                            &format!(
                                "gish: could not persist obfuscated api_key to {}: {e}",
                                source.display()
                            )
                        )
                    );
                }
            }
            Err(e) => eprintln!(
                "{}",
                style.paint_stderr(
                    YELLOW,
                    &format!(
                        "gish: {e}; leaving api_key un-obfuscated in {}",
                        source.display()
                    )
                )
            ),
        }
    }
    Ok(Some(raw.to_string()))
}

fn usage_value(c: &JsonCollector) -> Value {
    let mut map = Map::new();
    if let Some(v) = c.prompt_tokens {
        map.insert("prompt_tokens".into(), Value::from(v));
    }
    if let Some(v) = c.completion_tokens {
        map.insert("completion_tokens".into(), Value::from(v));
    }
    if let Some(v) = c.cache_hit_tokens {
        map.insert("prompt_cache_hit_tokens".into(), Value::from(v));
    }
    if let Some(v) = c.cache_miss_tokens {
        map.insert("prompt_cache_miss_tokens".into(), Value::from(v));
    }
    if map.is_empty() {
        Value::Null
    } else {
        Value::Object(map)
    }
}

fn print_json_output(collector: &JsonCollector, metadata: bool) {
    let mut map = Map::new();
    let messages =
        serde_json::to_value(&collector.messages).unwrap_or_else(|_| Value::Array(vec![]));
    map.insert("messages".into(), messages);
    if metadata {
        map.insert("usage".into(), usage_value(collector));
    }
    println!("{}", Value::Object(map));
}

fn run_agent(
    context_path: &Path,
    cfg: &Config,
    shell: &ShellKind,
    api_key: String,
    output: OutputOptions,
    metadata: bool,
) -> ExitCode {
    let provider = OpenAiCompat::new(cfg.provider.base_url.clone(), api_key);
    let mut collector = JsonCollector::default();
    let collector_opt = if output.json {
        Some(&mut collector)
    } else {
        None
    };
    match agent_loop::run(&provider, context_path, cfg, shell, output, collector_opt) {
        Ok(agent_loop::Outcome::Final(text)) => {
            if output.json {
                print_json_output(&collector, metadata);
            } else {
                print!("{text}");
                if !text.ends_with('\n') {
                    println!();
                }
            }
            ExitCode::SUCCESS
        }
        Ok(agent_loop::Outcome::MaxTurns) => {
            if output.json {
                print_json_output(&collector, metadata);
            }
            ExitCode::from(3)
        }
        Err(e) => {
            if let Some(provider_error) = e.downcast_ref::<ProviderError>() {
                eprintln!(
                    "{}",
                    output
                        .style
                        .paint_stderr(BOLD_RED, &format!("gish: {provider_error}"))
                );
                match provider_error {
                    ProviderError::Http { .. } => ExitCode::from(4),
                    ProviderError::Parse { .. } | ProviderError::Transport(_) => ExitCode::from(1),
                }
            } else {
                eprintln!(
                    "{}",
                    output.style.paint_stderr(BOLD_RED, &format!("gish: {e}"))
                );
                ExitCode::from(1)
            }
        }
    }
}
