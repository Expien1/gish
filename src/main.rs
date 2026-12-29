//! gish: single-command terminal agent harness.

mod config;
mod context;
mod provider;
mod shell;
mod types;

#[path = "loop.rs"]
mod agent_loop;

use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use argh::FromArgs;
use serde::Serialize;
use serde_json::Value;

use crate::agent_loop::{RunData, ToolRecord};
use crate::config::Config;
use crate::provider::ProviderError;
use crate::provider::openai_compat::OpenAiCompat;
use crate::shell::ShellKind;
use crate::types::Message;

/// Default context file name when `--context-jsonl` is not given.
const DEFAULT_CONTEXT_FILE: &str = "gish.jsonl";

/// gish - single-command terminal agent harness
#[derive(FromArgs)]
struct Args {
    /// JSONL context file path (default: gish.jsonl)
    #[argh(option, short = 'c')]
    context_jsonl: Option<PathBuf>,
    /// config TOML file path (default: nearest gish.toml, then user config)
    #[argh(option, short = 'f')]
    config: Option<PathBuf>,
    /// user input: literal text or path to an existing file (same as positional input)
    #[argh(option)]
    input: Option<String>,
    /// create the initial context template and exit
    #[argh(switch, short = 'i')]
    init: bool,
    /// print version and exit
    #[argh(switch, short = 'V')]
    version: bool,
    /// print per-turn usage and run summary to stderr
    #[argh(switch, short = 'v')]
    verbose: bool,
    /// print each model tool call to stderr
    #[argh(switch)]
    show_tool_calls: bool,
    /// print each tool result to stderr
    #[argh(switch)]
    show_tool_results: bool,
    /// output one complete JSON object to stdout instead of plain final text
    #[argh(switch, short = 'j')]
    json: bool,
    /// user input: literal text or path to an existing file (joined with spaces)
    #[argh(positional)]
    message: Vec<String>,
}

/// Error carrying the exit code and JSON error kind while keeping the exact
/// stderr message used by the CLI.
#[derive(Debug)]
struct UiError {
    exit: u8,
    kind: &'static str,
    message: String,
}

impl UiError {
    fn new(exit: u8, kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            exit,
            kind,
            message: message.into(),
        }
    }
}

#[derive(Serialize)]
struct JsonReport<'a> {
    content: Option<&'a str>,
    responses: &'a [Value],
    messages: &'a [Message],
    tool_results: &'a [ToolRecord],
    error: Option<Value>,
}

fn json_error(kind: &str, message: &str, status: Option<u16>, body: Option<&str>) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("type".into(), Value::String(kind.into()));
    map.insert("message".into(), Value::String(message.into()));
    if let Some(status) = status {
        map.insert("status".into(), Value::from(status));
    }
    if let Some(body) = body {
        map.insert("body".into(), Value::String(body.into()));
    }
    Value::Object(map)
}

fn print_json_report(content: Option<&str>, data: &RunData, error: Option<Value>) {
    let report = JsonReport {
        content,
        responses: &data.responses,
        messages: &data.messages,
        tool_results: &data.tool_results,
        error,
    };
    match serde_json::to_string(&report) {
        Ok(text) => println!("{text}"),
        Err(e) => eprintln!("gish: cannot serialize JSON output: {e}"),
    }
}

fn fail(json: bool, err: UiError) -> ExitCode {
    eprintln!("gish: {}", err.message);
    if json {
        print_json_report(
            None,
            &RunData::default(),
            Some(json_error(err.kind, &err.message, None, None)),
        );
    }
    ExitCode::from(err.exit)
}

fn main() -> ExitCode {
    let mut argv: Vec<String> = std::env::args().collect();
    let program = if argv.is_empty() {
        "gish".to_string()
    } else {
        argv.remove(0)
    };
    // argh always provides `--help`; accept the common `-h` alias too.
    let arg_refs: Vec<&str> = argv
        .iter()
        .map(|arg| if arg == "-h" { "--help" } else { arg.as_str() })
        .collect();
    let args = match Args::from_args(&[program.as_str()], &arg_refs) {
        Ok(a) => a,
        Err(exit) => {
            if exit.status.is_ok() {
                print!("{}", exit.output);
                return ExitCode::SUCCESS;
            }
            eprint!("{}", exit.output);
            return ExitCode::from(2);
        }
    };

    if args.json && (args.init || args.version) {
        return fail(
            true,
            UiError::new(
                2,
                "usage",
                "--json cannot be combined with --init or --version",
            ),
        );
    }

    if args.version {
        println!("gish {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    let context_path = args
        .context_jsonl
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_CONTEXT_FILE));

    if args.init {
        if context_path.exists() {
            eprintln!(
                "gish: {} already exists; not overwriting",
                context_path.display()
            );
            return ExitCode::from(2);
        }
        if let Err(e) = context::init(&context_path) {
            eprintln!("gish: {e}");
            return ExitCode::from(1);
        }
        let config_path = args
            .config
            .clone()
            .unwrap_or_else(|| PathBuf::from(config::DEFAULT_CONFIG_FILE));
        let detected = shell::resolve(None)
            .ok()
            .map(|s| s.path.to_string_lossy().into_owned());
        return match config::write_init_template(&config_path, detected.as_deref()) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => {
                eprintln!(
                    "gish: {} already exists; left unchanged",
                    config_path.display()
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("gish: {e}");
                ExitCode::from(1)
            }
        };
    }

    let loaded_cfg = match config::resolve(args.config.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            return fail(
                args.json,
                UiError::new(2, "config", format!("invalid configuration: {e}")),
            );
        }
    };
    let cfg = &loaded_cfg.config;

    if !context_path.is_file() {
        return fail(
            args.json,
            UiError::new(
                2,
                "config",
                format!(
                    "context file not found: {}; run `gish --init` (or `gish --init --context-jsonl <path>`) first",
                    context_path.display()
                ),
            ),
        );
    }

    let display = agent_loop::DisplayOptions {
        verbose: args.verbose || cfg.gish.verbose,
        show_tool_calls: args.show_tool_calls || cfg.gish.show_tool_calls,
        show_tool_results: args.show_tool_results || cfg.gish.show_tool_results,
    };
    match gather_input(&args) {
        Ok(Some(text)) => run_with_new_input(&context_path, &loaded_cfg, &text, display, args.json),
        Ok(None) => run_with_pending_input(&context_path, &loaded_cfg, display, args.json),
        Err(err) => fail(args.json, err),
    }
}

/// Resolve an input argument: an existing file path is read as text, otherwise
/// the argument itself is literal message text.
fn resolve_input_arg(raw: &str) -> Result<String, UiError> {
    let path = Path::new(raw);
    if path.is_file() {
        std::fs::read_to_string(path)
            .map_err(|e| UiError::new(1, "runtime", format!("cannot read {}: {e}", path.display())))
    } else {
        Ok(raw.to_string())
    }
}

/// Collect text from `--input`, positional args, or piped stdin.
///
/// Returns `Ok(None)` when none was provided, or an error when more than one
/// source is present or a file cannot be read.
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
            .map_err(|e| UiError::new(1, "runtime", format!("cannot read stdin: {e}")))?;
        if !text.is_empty() {
            sources.push(text);
        }
    }

    match sources.len() {
        0 => Ok(None),
        1 => Ok(sources.pop()),
        _ => Err(UiError::new(
            2,
            "input",
            "multiple input sources provided; provide exactly one of --input, positional argument, or stdin",
        )),
    }
}

fn resolve_shell_and_persist(loaded: &config::LoadedConfig) -> Result<ShellKind, UiError> {
    let configured = loaded
        .config
        .gish
        .shell
        .as_deref()
        .map(|p| p.to_string_lossy().into_owned());
    let shell = shell::resolve(configured.as_deref())
        .map_err(|e| UiError::new(2, "config", format!("invalid configuration: {e}")))?;
    let resolved_str = shell.path.to_string_lossy().into_owned();
    let needs_write = match &loaded.config.gish.shell {
        Some(existing) => existing.as_path() != shell.path.as_path(),
        None => true,
    };
    if needs_write
        && let Some(path) = &loaded.source_file
        && let Err(e) = config::write_shell_setting(path, &resolved_str)
    {
        eprintln!(
            "gish: could not persist shell path to {}: {e}",
            path.display()
        );
    }
    Ok(shell)
}

fn run_with_new_input(
    context_path: &Path,
    loaded: &config::LoadedConfig,
    text: &str,
    display: agent_loop::DisplayOptions,
    json: bool,
) -> ExitCode {
    let cfg = &loaded.config;
    let Some(api_key) = require_api_key(cfg) else {
        return fail(json, UiError::new(2, "config", "api_key not set in config"));
    };
    let shell = match resolve_shell_and_persist(loaded) {
        Ok(s) => s,
        Err(err) => return fail(json, err),
    };
    if let Err(e) = context::append(context_path, &Message::user(text)) {
        return fail(json, UiError::new(1, "runtime", e));
    }
    run_agent(
        context_path,
        cfg,
        &shell,
        api_key,
        display,
        json,
        Some(text),
    )
}

fn run_with_pending_input(
    context_path: &Path,
    loaded: &config::LoadedConfig,
    display: agent_loop::DisplayOptions,
    json: bool,
) -> ExitCode {
    let cfg = &loaded.config;
    let loaded_ctx = match context::load(context_path) {
        Ok(l) => l,
        Err(e) => return fail(json, UiError::new(1, "runtime", e)),
    };
    for warning in &loaded_ctx.warnings {
        eprintln!("gish: {warning}");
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
        if json {
            print_json_report(None, &RunData::default(), None);
        }
        return ExitCode::SUCCESS;
    }
    let Some(api_key) = require_api_key(cfg) else {
        return fail(json, UiError::new(2, "config", "api_key not set in config"));
    };
    let shell = match resolve_shell_and_persist(loaded) {
        Ok(s) => s,
        Err(err) => return fail(json, err),
    };
    run_agent(context_path, cfg, &shell, api_key, display, json, None)
}

fn require_api_key(cfg: &Config) -> Option<String> {
    cfg.provider
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(str::to_string)
}

fn run_agent(
    context_path: &Path,
    cfg: &Config,
    shell: &ShellKind,
    api_key: String,
    display: agent_loop::DisplayOptions,
    json: bool,
    new_user: Option<&str>,
) -> ExitCode {
    let provider = OpenAiCompat::new(cfg.provider.base_url.clone(), api_key);
    let mut data = RunData::default();
    if let Some(text) = new_user {
        data.messages.push(Message::user(text));
    }
    let collector = if json { Some(&mut data) } else { None };
    match agent_loop::run(&provider, context_path, cfg, shell, display, collector) {
        Ok(agent_loop::Outcome::Final(text)) => {
            if json {
                print_json_report(Some(&text), &data, None);
            } else {
                print!("{text}");
                if !text.ends_with('\n') {
                    println!();
                }
            }
            ExitCode::SUCCESS
        }
        Ok(agent_loop::Outcome::MaxTurns) => {
            if json {
                print_json_report(
                    None,
                    &data,
                    Some(json_error(
                        "max_turns",
                        "MAX_TURNS reached without final answer",
                        None,
                        None,
                    )),
                );
            }
            ExitCode::from(3)
        }
        Err(e) => {
            if let Some(provider_error) = e.downcast_ref::<ProviderError>() {
                eprintln!("gish: {provider_error}");
                let (exit, err) = match provider_error {
                    ProviderError::Http { status, body } => (
                        4u8,
                        json_error(
                            "http",
                            &format!("provider returned HTTP {status}"),
                            Some(*status),
                            Some(body),
                        ),
                    ),
                    ProviderError::Parse { message, body } => (
                        1u8,
                        json_error(
                            "parse",
                            &format!("invalid provider response: {message}"),
                            None,
                            Some(body),
                        ),
                    ),
                    ProviderError::Transport(message) => {
                        (1u8, json_error("transport", message, None, None))
                    }
                };
                if json {
                    print_json_report(None, &data, Some(err));
                }
                ExitCode::from(exit)
            } else {
                eprintln!("gish: {e}");
                if json {
                    print_json_report(
                        None,
                        &data,
                        Some(json_error("runtime", &e.to_string(), None, None)),
                    );
                }
                ExitCode::from(1)
            }
        }
    }
}
