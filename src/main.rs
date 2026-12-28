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

use crate::config::Config;
use crate::provider::openai_compat::OpenAiCompat;
use crate::provider::ProviderError;
use crate::types::Message;

/// gish - single-command terminal agent harness
#[derive(FromArgs)]
struct Args {
    /// path to the JSONL context file
    #[argh(option)]
    context_file: Option<PathBuf>,
    /// read file contents as one user message and append it
    #[argh(option)]
    input_file: Option<PathBuf>,
    /// override the model name from config
    #[argh(option)]
    model: Option<String>,
    /// create the initial context template and exit
    #[argh(switch)]
    init: bool,
    /// print version and exit
    #[argh(switch)]
    version: bool,
    /// print token usage to stderr
    #[argh(switch)]
    verbose: bool,
    /// user message text (joined with spaces if multiple)
    #[argh(positional, greedy)]
    input: Vec<String>,
}

fn main() -> ExitCode {
    let mut argv: Vec<String> = std::env::args().collect();
    let program = if argv.is_empty() {
        "gish".to_string()
    } else {
        argv.remove(0)
    };
    let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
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

    if args.version {
        println!("gish {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    let Some(context_path) = args.context_file.clone() else {
        eprintln!("gish: --context-file is required");
        return ExitCode::from(2);
    };

    if args.init {
        if context_path.exists() {
            eprintln!(
                "gish: {} already exists; not overwriting",
                context_path.display()
            );
            return ExitCode::from(2);
        }
        return match context::init(&context_path) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("gish: {e}");
                ExitCode::from(1)
            }
        };
    }

    let cfg = match Config::resolve(args.model.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("gish: invalid configuration: {e}");
            return ExitCode::from(2);
        }
    };

    if !context_path.is_file() {
        eprintln!(
            "gish: context file not found: {}; run `gish --init --context-file <path>` first",
            context_path.display()
        );
        return ExitCode::from(2);
    }

    match gather_input(&args) {
        Ok(Some(text)) => run_with_new_input(&context_path, &cfg, &text, args.verbose),
        Ok(None) => run_with_pending_input(&context_path, &cfg, args.verbose),
        Err(code) => code,
    }
}

/// Collect text from `--input-file`, piped stdin, or positional args.
///
/// Returns `Ok(None)` when none was provided, or an error exit code when more
/// than one source is present or a file cannot be read.
fn gather_input(args: &Args) -> Result<Option<String>, ExitCode> {
    let mut sources: Vec<String> = Vec::new();

    if let Some(path) = &args.input_file {
        match std::fs::read_to_string(path) {
            Ok(t) => sources.push(t),
            Err(e) => {
                eprintln!("gish: cannot read {}: {e}", path.display());
                return Err(ExitCode::from(1));
            }
        }
    }
    if !std::io::stdin().is_terminal() {
        let mut text = String::new();
        if let Err(e) = std::io::stdin().read_to_string(&mut text) {
            eprintln!("gish: cannot read stdin: {e}");
            return Err(ExitCode::from(1));
        }
        if !text.is_empty() {
            sources.push(text);
        }
    }
    if !args.input.is_empty() {
        sources.push(args.input.join(" "));
    }

    match sources.len() {
        0 => Ok(None),
        1 => Ok(sources.pop()),
        _ => {
            eprintln!(
                "gish: multiple input sources provided; provide exactly one of --input-file, stdin, or positional argument"
            );
            Err(ExitCode::from(2))
        }
    }
}

fn run_with_new_input(context_path: &Path, cfg: &Config, text: &str, verbose: bool) -> ExitCode {
    let Some(api_key) = require_api_key() else {
        return ExitCode::from(2);
    };
    if let Err(e) = context::append(context_path, &Message::user(text)) {
        eprintln!("gish: {e}");
        return ExitCode::from(1);
    }
    run_agent(context_path, cfg, api_key, verbose)
}

fn run_with_pending_input(context_path: &Path, cfg: &Config, verbose: bool) -> ExitCode {
    let loaded = match context::load(context_path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("gish: {e}");
            return ExitCode::from(1);
        }
    };
    for warning in &loaded.warnings {
        eprintln!("gish: {warning}");
    }
    let pending = loaded
        .messages
        .last()
        .map(|m| m.role == "user")
        .unwrap_or(false);
    if !pending {
        eprintln!(
            "gish: no pending user input. Append a user message to context.jsonl, or provide input via --input-file, stdin, or argument."
        );
        return ExitCode::SUCCESS;
    }
    let Some(api_key) = require_api_key() else {
        return ExitCode::from(2);
    };
    run_agent(context_path, cfg, api_key, verbose)
}

fn require_api_key() -> Option<String> {
    match std::env::var("DEEPSEEK_API_KEY") {
        Ok(key) if !key.trim().is_empty() => Some(key),
        _ => {
            eprintln!("gish: DEEPSEEK_API_KEY not set");
            None
        }
    }
}

fn run_agent(context_path: &Path, cfg: &Config, api_key: String, verbose: bool) -> ExitCode {
    let provider = OpenAiCompat::new(cfg.base_url.clone(), api_key);
    match agent_loop::run(&provider, context_path, cfg, verbose) {
        Ok(agent_loop::Outcome::Final(text)) => {
            print!("{text}");
            if !text.ends_with('\n') {
                println!();
            }
            ExitCode::SUCCESS
        }
        Ok(agent_loop::Outcome::MaxTurns) => ExitCode::from(3),
        Err(e) => {
            if let Some(provider_error) = e.downcast_ref::<ProviderError>() {
                eprintln!("gish: {provider_error}");
                match provider_error {
                    ProviderError::Http { .. } => ExitCode::from(4),
                    ProviderError::Parse { .. } | ProviderError::Transport(_) => ExitCode::from(1),
                }
            } else {
                eprintln!("gish: {e}");
                ExitCode::from(1)
            }
        }
    }
}
