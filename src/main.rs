//! gish: single-command terminal agent harness.

#[path = "loop.rs"]
mod agent_loop;
mod cli;
mod config;
mod context;
mod input;
mod output;
mod provider;
mod secret;
mod shell;
mod style;
mod tools;
mod types;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use argh::FromArgs;

use crate::agent_loop::Outcome;
use crate::cli::{
    Args, DEFAULT_CONTEXT_FILE, UiError, dry_run_conflict, format_conflict, init_conflict,
    obfuscate_conflict, prescan_color_choice, print_help, print_request_conflict, stream_conflict,
};
use crate::config::{ColorChoice, Config, OutputFormat};
use crate::context::ContextStore;
use crate::input::{gather_init_prompt, gather_input};
use crate::output::{
    JsonCollector, OutputOptions, RunOutput, print_json_output, print_jsonl_output,
    print_prepared_request,
};
use crate::provider::ChatRequest;
use crate::provider::ProviderError;
use crate::provider::openai_compat::{OpenAiCompat, PreparedRequest};
use crate::shell::ShellKind;
use crate::style::{BOLD_RED, DIM, Styler, YELLOW};
use crate::types::Message;

fn fail(err: UiError, style: &Styler) -> ExitCode {
    eprintln!(
        "{}",
        style.paint_stderr(BOLD_RED, &format!("gish: {}", err.message))
    );
    if err.hint {
        print_help_hint(style);
    }
    ExitCode::from(err.exit)
}

/// Print the concise "try --help" hint (dim) after usage errors.
fn print_help_hint(style: &Styler) {
    eprintln!(
        "{}",
        style.paint_stderr(DIM, "Try 'gish --help' for usage.")
    );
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
            print_help_hint(&style);
            return ExitCode::from(2);
        }
    };
    let mut style = Styler::new(args.color.unwrap_or(ColorChoice::Auto));

    if let Some((on, off)) = args.flag_pair_conflict() {
        return fail(
            UiError::usage(format!("{on} cannot be combined with {off}")),
            &style,
        );
    }

    if args.format.is_some()
        && let Some(option) = format_conflict(&args)
    {
        return fail(
            UiError::usage(format!("{option} cannot be combined with --format")),
            &style,
        );
    }

    if args.init
        && let Some(option) = init_conflict(&args)
    {
        return fail(
            UiError::usage(format!("{option} cannot be combined with --init")),
            &style,
        );
    }

    if args.obfuscate_key
        && let Some(option) = obfuscate_conflict(&args)
    {
        return fail(
            UiError::usage(format!("{option} cannot be combined with --obfuscate-key")),
            &style,
        );
    }

    if args.stream_override().is_some()
        && let Some(option) = stream_conflict(&args)
    {
        let flag = if args.stream {
            "--stream"
        } else {
            "--no-stream"
        };
        return fail(
            UiError::usage(format!("{option} cannot be combined with {flag}")),
            &style,
        );
    }

    if args.dry_run
        && let Some(option) = dry_run_conflict(&args)
    {
        return fail(
            UiError::usage(format!("{option} cannot be combined with --dry-run")),
            &style,
        );
    }

    if args.print_request
        && let Some(option) = print_request_conflict(&args)
    {
        return fail(
            UiError::usage(format!("{option} cannot be combined with --print-request")),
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
    if let Some(enable) = args.tools_override() {
        loaded_cfg.config.runtime.enable_tools = enable;
    }
    if let Some(save) = args.save_override() {
        loaded_cfg.config.runtime.save_context = save;
    }
    let cfg = &loaded_cfg.config;
    style = Styler::new(args.color.unwrap_or(cfg.output.color));
    let effective_format = args.format.unwrap_or(cfg.output.format);
    let effective_structured = effective_format != OutputFormat::Text;
    let effective_stream = args.stream_override().unwrap_or(cfg.output.stream);
    let effective_thinking = args.thinking_override().unwrap_or(cfg.output.thinking);
    let effective_metadata = args.metadata_override().unwrap_or(cfg.output.metadata);
    let effective_tool_output = args.tool_output.unwrap_or(cfg.output.tools);
    for warning in &loaded_cfg.warnings {
        // The stream_options note only applies to non-streaming requests.
        if effective_stream && warning.contains("`stream_options`") {
            continue;
        }
        eprintln!(
            "{}",
            style.paint_stderr(YELLOW, &format!("gish: {warning}"))
        );
    }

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

    if args.print_request {
        return print_request(&context_path, &loaded_cfg, &style);
    }

    if args.dry_run {
        let input = match gather_input(&args) {
            Ok(input) => input,
            Err(err) => return fail(err, &style),
        };
        return dry_run(&context_path, &loaded_cfg, input, &style);
    }

    if effective_stream && effective_structured {
        return fail(
            UiError::usage("streaming output cannot be combined with JSON output"),
            &style,
        );
    }

    let output = OutputOptions {
        format: effective_format,
        tools: effective_tool_output,
        thinking: effective_thinking,
        style,
        stream: effective_stream,
    };
    let metadata = effective_metadata;
    if metadata && output.format != OutputFormat::Json {
        return fail(
            UiError::usage(
                "--metadata-output requires JSON output (--format json or [output] format = \"json\")",
            ),
            &style,
        );
    }

    match gather_input(&args) {
        Ok(Some(text)) => {
            let mut store = match open_context_store(&context_path, cfg.runtime.save_context) {
                Ok(store) => store,
                Err(err) => return fail(err, &style),
            };
            run_with_new_input(&mut store, &loaded_cfg, &text, output, metadata)
        }
        Ok(None) => {
            let mut store = match open_context_store(&context_path, cfg.runtime.save_context) {
                Ok(store) => store,
                Err(err) => return fail(err, &style),
            };
            run_with_pending_input(&mut store, &loaded_cfg, output, metadata)
        }
        Err(err) => fail(err, &style),
    }
}

/// Open the context backend for this run: the file on disk normally, or an
/// in-memory snapshot when `[runtime] save_context` is false.
fn open_context_store(context_path: &Path, save_context: bool) -> Result<ContextStore, UiError> {
    if save_context {
        Ok(ContextStore::disk(context_path))
    } else {
        ContextStore::memory(context_path).map_err(|e| UiError::new(1, e))
    }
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
    store: &mut ContextStore,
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
    if let Err(err) = require_provider_target(loaded) {
        return fail(err, &output.style);
    }
    let shell = match resolve_shell_and_persist(loaded, &output.style) {
        Ok(s) => s,
        Err(err) => return fail(err, &output.style),
    };
    if let Err(e) = store.append(&Message::user(text)) {
        return fail(UiError::new(1, e), &output.style);
    }
    run_agent(store, cfg, &shell, api_key, output, metadata)
}

fn run_with_pending_input(
    store: &mut ContextStore,
    loaded: &config::LoadedConfig,
    output: OutputOptions,
    metadata: bool,
) -> ExitCode {
    let cfg = &loaded.config;
    let loaded_ctx = match store.load(&context::Repair {
        invalid_lines: cfg.repair.invalid_lines,
        tool_pairing: cfg.repair.tool_pairing,
    }) {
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
        if output.format == OutputFormat::Json {
            print_json_output(&JsonCollector::default(), metadata);
        }
        return ExitCode::SUCCESS;
    }
    let api_key = match require_api_key(loaded, &output.style) {
        Ok(Some(k)) => k,
        Ok(None) => return fail(UiError::new(2, "api_key not set in config"), &output.style),
        Err(err) => return fail(err, &output.style),
    };
    if let Err(err) = require_provider_target(loaded) {
        return fail(err, &output.style);
    }
    let shell = match resolve_shell_and_persist(loaded, &output.style) {
        Ok(s) => s,
        Err(err) => return fail(err, &output.style),
    };
    run_agent(store, cfg, &shell, api_key, output, metadata)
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

/// Require `[provider] base_url` and `model` (gish has no built-in vendor defaults).
fn require_provider_target(loaded: &config::LoadedConfig) -> Result<(), UiError> {
    let has_endpoint = loaded
        .config
        .provider
        .endpoint
        .as_deref()
        .map(str::trim)
        .is_some_and(|e| !e.is_empty());
    if !has_endpoint && loaded.config.provider.base_url.trim().is_empty() {
        return Err(UiError::new(2, "base_url not set in config"));
    }
    if loaded.config.provider.model.trim().is_empty() {
        return Err(UiError::new(2, "model not set in config"));
    }
    Ok(())
}

/// Resolve the shell description and build the prepared request for previews.
///
/// Uses a placeholder key (`***` / `<unset>`) so no key resolution, obfuscation
/// write-back, or shell persistence happens.
fn prepare_preview(
    cfg: &Config,
    messages: &[Message],
    stream: bool,
) -> Result<PreparedRequest, UiError> {
    let configured_shell = cfg
        .runtime
        .shell
        .as_deref()
        .map(|p| p.to_string_lossy().into_owned());
    let shell = shell::resolve(configured_shell.as_deref())
        .map_err(|e| UiError::new(2, format!("invalid configuration: {e}")))?;
    let shell_info = shell.model_description();
    let has_key = cfg
        .provider
        .api_key
        .as_deref()
        .map(str::trim)
        .is_some_and(|k| !k.is_empty());
    let placeholder_key = if has_key { "***" } else { "<unset>" };
    let request = ChatRequest {
        model: &cfg.provider.model,
        messages,
        enable_tools: cfg.runtime.enable_tools,
        shell_info: &shell_info,
        body_extras: &cfg.provider.body_extras,
        stream,
    };
    let provider = OpenAiCompat::new(cfg.provider.base_url.clone(), placeholder_key)
        .with_headers(cfg.provider.headers.clone())
        .with_endpoint(cfg.provider.endpoint.clone());
    Ok(provider.prepare(&request))
}

/// Print the request gish would send for the current context, then exit.
///
/// Read-only: no context repair writes, no shell persistence, no obfuscation
/// write-back, no network request.
fn print_request(context_path: &Path, loaded: &config::LoadedConfig, style: &Styler) -> ExitCode {
    if let Err(err) = require_provider_target(loaded) {
        return fail(err, style);
    }
    let cfg = &loaded.config;
    let loaded_ctx = match context::load(
        context_path,
        &context::Repair {
            invalid_lines: false,
            tool_pairing: false,
        },
    ) {
        Ok(loaded) => loaded,
        Err(e) => return fail(UiError::new(1, e), style),
    };
    for warning in &loaded_ctx.warnings {
        eprintln!(
            "{}",
            style.paint_stderr(YELLOW, &format!("gish: {warning}"))
        );
    }
    match prepare_preview(cfg, &loaded_ctx.messages, cfg.output.stream) {
        Ok(prepared) => {
            print_prepared_request(&prepared);
            ExitCode::SUCCESS
        }
        Err(err) => fail(err, style),
    }
}

/// Print the first request of a simulated run (pending input included), then exit.
///
/// Fully side-effect free: context repairs are applied in memory only, the
/// shell and api_key are never written back, the input is not appended to disk,
/// and no network request is sent.
fn dry_run(
    context_path: &Path,
    loaded: &config::LoadedConfig,
    input: Option<String>,
    style: &Styler,
) -> ExitCode {
    let cfg = &loaded.config;
    if let Err(err) = require_provider_target(loaded) {
        return fail(err, style);
    }
    let repair = context::Repair {
        invalid_lines: cfg.repair.invalid_lines,
        tool_pairing: cfg.repair.tool_pairing,
    };
    let mut loaded_ctx = match context::load_readonly(context_path, &repair) {
        Ok(ctx) => ctx,
        Err(e) => return fail(UiError::new(1, e), style),
    };
    for warning in &loaded_ctx.warnings {
        eprintln!(
            "{}",
            style.paint_stderr(YELLOW, &format!("gish: {warning}"))
        );
    }
    match input {
        Some(text) => loaded_ctx.messages.push(Message::user(text)),
        None => {
            let pending = loaded_ctx
                .messages
                .last()
                .map(|m| m.role == "user")
                .unwrap_or(false);
            if !pending {
                eprintln!(
                    "gish: no pending user input. Append a user message to the context file, or provide input via --input, positional argument, or stdin."
                );
                return ExitCode::SUCCESS;
            }
        }
    }
    match prepare_preview(cfg, &loaded_ctx.messages, cfg.output.stream) {
        Ok(prepared) => {
            print_prepared_request(&prepared);
            ExitCode::SUCCESS
        }
        Err(err) => fail(err, style),
    }
}

fn run_agent(
    store: &mut ContextStore,
    cfg: &Config,
    shell: &ShellKind,
    api_key: String,
    output: OutputOptions,
    metadata: bool,
) -> ExitCode {
    let provider = OpenAiCompat::new(cfg.provider.base_url.clone(), api_key)
        .with_headers(cfg.provider.headers.clone())
        .with_endpoint(cfg.provider.endpoint.clone());
    let mut collector = JsonCollector::default();
    let (result, content_streamed) = {
        let mut sink = RunOutput::new(
            output,
            if output.format != OutputFormat::Text {
                Some(&mut collector)
            } else {
                None
            },
        );
        let result = agent_loop::run(&provider, store, cfg, shell, &mut sink);
        (result, sink.content_was_streamed())
    };
    match result {
        Ok(Outcome::Final(text)) => {
            match output.format {
                OutputFormat::Json => print_json_output(&collector, metadata),
                OutputFormat::Jsonl => print_jsonl_output(&collector),
                OutputFormat::Text => {
                    if !output.stream || !content_streamed {
                        print!("{text}");
                        if !text.ends_with('\n') {
                            println!();
                        }
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Ok(Outcome::MaxTurns) => {
            match output.format {
                OutputFormat::Json => print_json_output(&collector, metadata),
                OutputFormat::Jsonl => print_jsonl_output(&collector),
                OutputFormat::Text => {}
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
