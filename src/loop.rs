//! Agent loop: the only place that coordinates the provider and the shell tool.

use std::path::Path;
use std::time::Instant;

use serde::Serialize;
use serde_json::Value;

use crate::config::Config;
use crate::context;
use crate::provider::openai_compat::parse_shell_args;
use crate::provider::{ChatRequest, Provider};
use crate::shell::{self, ShellKind};
use crate::types::Message;

/// Maximum characters shown for one tool command or result body on stderr.
const DISPLAY_MAX_CHARS: usize = 2000;

/// Which diagnostic sections to print to stderr.
#[derive(Debug, Clone, Copy, Default)]
pub struct DisplayOptions {
    /// Per-turn usage/timing lines plus a final summary.
    pub verbose: bool,
    /// Print each model tool call (name, command/arguments, timeout).
    pub show_tool_calls: bool,
    /// Print each tool result (exit code, duration, output preview).
    pub show_tool_results: bool,
}

/// Data collected for `--json` output. Only populated when explicitly requested.
#[derive(Debug, Clone, Default)]
pub struct RunData {
    /// Complete raw provider response JSON objects, one per request.
    pub responses: Vec<Value>,
    /// Messages appended during this run (OpenAI chat format), in order.
    pub messages: Vec<Message>,
    /// Full per-tool execution records (including untruncated output).
    pub tool_results: Vec<ToolRecord>,
}

/// One tool execution record for `--json` output.
#[derive(Debug, Clone, Serialize)]
pub struct ToolRecord {
    /// Id of the assistant tool call this result answers.
    pub tool_call_id: String,
    /// Tool name (always `shell` for gish v1).
    pub name: String,
    /// Raw arguments JSON string as sent by the model.
    pub arguments: String,
    /// Parsed command, or `null` when arguments were invalid.
    pub command: Option<String>,
    /// Parsed timeout seconds, or `null` when omitted/invalid.
    pub timeout_s: Option<f64>,
    /// Exit code; `null` on timeout, `-1` for validation/spawn errors.
    pub exit_code: Option<i32>,
    /// Whether the command was killed by the timeout.
    pub timed_out: bool,
    /// Wall-clock duration in seconds, or `null` when the command did not run.
    pub duration_s: Option<f64>,
    /// Complete merged stdout+stderr output (never truncated).
    pub output: String,
    /// Whether the model-visible tool message was truncated.
    pub output_truncated: bool,
}

/// How a loop run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Model produced a final text answer (already appended to JSONL).
    Final(String),
    /// `MAX_TURNS` was exhausted without a final answer.
    MaxTurns,
}

struct Stats {
    started: Instant,
    turns: usize,
    prompt: u64,
    completion: u64,
    cache_hit: u64,
    cache_miss: u64,
    tool_calls: usize,
    tool_time_s: f64,
}

impl Stats {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            turns: 0,
            prompt: 0,
            completion: 0,
            cache_hit: 0,
            cache_miss: 0,
            tool_calls: 0,
            tool_time_s: 0.0,
        }
    }

    fn cache_rate(&self) -> f64 {
        let total = self.cache_hit + self.cache_miss;
        if total == 0 {
            0.0
        } else {
            self.cache_hit as f64 * 100.0 / total as f64
        }
    }

    fn print_summary(&self) {
        eprintln!();
        eprintln!(
            "gish: summary turns={} wall={:.2}s tokens={}/{} cache={}/{}({:.1}%) tools={} tool_time={:.2}s",
            self.turns,
            self.started.elapsed().as_secs_f64(),
            self.prompt,
            self.completion,
            self.cache_hit,
            self.cache_hit + self.cache_miss,
            self.cache_rate(),
            self.tool_calls,
            self.tool_time_s
        );
        eprintln!();
    }
}

/// Run the agent loop against `context_path`.
///
/// Every turn reloads the JSONL from disk so serialization/deserialization of
/// `reasoning_content` and `tool_calls` is exercised on every request.
pub fn run(
    provider: &dyn Provider,
    context_path: &Path,
    config: &Config,
    shell: &ShellKind,
    display: DisplayOptions,
    data: Option<&mut RunData>,
) -> anyhow::Result<Outcome> {
    let mut stats = Stats::new();
    if display.verbose {
        eprintln!();
        eprintln!(
            "gish: context={} model={} shell={}",
            fmt_value(&context_path.to_string_lossy()),
            fmt_value(&config.provider.model),
            fmt_value(&shell.display_name())
        );
    }
    let result = run_inner(
        provider,
        context_path,
        config,
        shell,
        display,
        &mut stats,
        data,
    );
    if display.verbose {
        stats.print_summary();
    }
    result
}

fn run_inner(
    provider: &dyn Provider,
    context_path: &Path,
    config: &Config,
    shell: &ShellKind,
    display: DisplayOptions,
    stats: &mut Stats,
    mut data: Option<&mut RunData>,
) -> anyhow::Result<Outcome> {
    let initial = context::load(context_path).map_err(anyhow::Error::msg)?;
    print_warnings(&initial.warnings);
    let system_hash = context::context_system_hash(&initial);

    let mut last_tool_output = String::new();
    let mut outcome = None;
    let shell_info = shell.model_description();

    let mut turn_index = 0usize;
    loop {
        if let Some(limit) = config.gish.max_turns
            && turn_index >= limit as usize
        {
            break;
        }
        turn_index += 1;
        let loaded = context::load(context_path).map_err(anyhow::Error::msg)?;
        let request = ChatRequest {
            model: &config.provider.model,
            messages: &loaded.messages,
            reasoning_effort: config.provider.reasoning_effort.as_deref(),
            include_tools: true,
            max_tokens: config.provider.max_tokens,
            shell_info: &shell_info,
        };
        stats.turns += 1;
        let turn_started = Instant::now();
        let response = provider.chat(&request).map_err(anyhow::Error::new)?;
        let request_s = turn_started.elapsed().as_secs_f64();
        if let Some(d) = data.as_deref_mut() {
            d.responses.push(response.raw.clone());
        }

        if let Some(usage) = &response.usage {
            stats.prompt += usage.prompt_tokens.unwrap_or(0);
            stats.completion += usage.completion_tokens.unwrap_or(0);
            stats.cache_hit += usage.cache_hit_tokens().unwrap_or(0);
            stats.cache_miss += usage.cache_miss_tokens().unwrap_or(0);
        }
        if display.verbose {
            let mut line = format!("gish: turn={} request={:.2}s", stats.turns, request_s);
            match &response.usage {
                Some(usage) => {
                    let hit = usage.cache_hit_tokens().unwrap_or(0);
                    let miss = usage.cache_miss_tokens().unwrap_or(0);
                    let total = hit + miss;
                    let rate = if total == 0 {
                        0.0
                    } else {
                        hit as f64 * 100.0 / total as f64
                    };
                    line.push_str(&format!(
                        " tokens={}/{} cache={}/{}({:.1}%)",
                        opt(usage.prompt_tokens),
                        opt(usage.completion_tokens),
                        hit,
                        total,
                        rate
                    ));
                }
                None => line.push_str(" tokens=none cache=none"),
            }
            let reasoning_chars = response
                .reasoning_content
                .as_deref()
                .map(|s| s.chars().count())
                .unwrap_or(0);
            line.push_str(&format!(
                " reasoning={}ch tools={}",
                reasoning_chars,
                response.tool_calls.len()
            ));
            eprintln!("{line}");
        }

        if response.tool_calls.is_empty() {
            let content = response.content.unwrap_or_default();
            let message =
                Message::assistant(Some(content.clone()), response.reasoning_content, None);
            context::append(context_path, &message).map_err(anyhow::Error::msg)?;
            if let Some(d) = data.as_deref_mut() {
                d.messages.push(message);
            }
            outcome = Some(Outcome::Final(content));
            break;
        }

        if response.tool_calls.len() > 1 {
            eprintln!("gish: multiple tool_calls returned; only the first is executed");
        }
        let tool_call = response
            .tool_calls
            .into_iter()
            .next()
            .expect("non-empty tool_calls");
        let assistant = Message::assistant(
            None,
            response.reasoning_content,
            Some(vec![tool_call.clone()]),
        );
        context::append(context_path, &assistant).map_err(anyhow::Error::msg)?;
        if let Some(d) = data.as_deref_mut() {
            d.messages.push(assistant);
        }

        stats.tool_calls += 1;
        let parsed = parse_shell_args(&tool_call.function.arguments);
        if display.show_tool_calls {
            match &parsed {
                Ok(args) => {
                    eprintln!();
                    eprintln!("gish> {}", args.command);
                    eprintln!();
                    let timeout = args.timeout_s.unwrap_or(shell::DEFAULT_TIMEOUT_S as f64);
                    eprintln!("timeout={}s", format_seconds(timeout));
                    eprintln!();
                }
                Err(_) => {
                    eprintln!();
                    eprintln!(
                        "gish> {}",
                        truncate_display(&tool_call.function.arguments).0
                    );
                    eprintln!();
                    eprintln!("timeout=none");
                    eprintln!();
                }
            }
        }

        let parsed_command = match &parsed {
            Ok(args) => Some(args.command.clone()),
            Err(_) => None,
        };
        let parsed_timeout = match &parsed {
            Ok(args) => args.timeout_s,
            Err(_) => None,
        };
        let (
            result_content,
            display_body,
            exit_code,
            duration_s,
            timed_out,
            output_truncated,
            full_output,
        ) = match parsed {
            Ok(args) => match shell::run(shell, &args.command, args.timeout_s) {
                Ok(output) => {
                    stats.tool_time_s += output.duration_s;
                    let truncated = output.full_output.is_some();
                    let full = output
                        .full_output
                        .clone()
                        .unwrap_or_else(|| output.output.clone());
                    let content = output.tool_content();
                    (
                        content,
                        output.output,
                        output.exit_code,
                        Some(output.duration_s),
                        output.timed_out,
                        truncated,
                        full,
                    )
                }
                Err(e) => {
                    let content = format!("exit_code: -1\nstderr: gish: {e}");
                    (
                        content.clone(),
                        content.clone(),
                        Some(-1),
                        None,
                        false,
                        false,
                        content,
                    )
                }
            },
            Err(_) => {
                let content = "exit_code: -1\nstderr: gish: invalid tool arguments".to_string();
                (
                    content.clone(),
                    content.clone(),
                    Some(-1),
                    None,
                    false,
                    false,
                    content,
                )
            }
        };
        if let Some(d) = data.as_deref_mut() {
            d.tool_results.push(ToolRecord {
                tool_call_id: tool_call.id.clone(),
                name: tool_call.function.name.clone(),
                arguments: tool_call.function.arguments.clone(),
                command: parsed_command,
                timeout_s: parsed_timeout,
                exit_code,
                timed_out,
                duration_s,
                output: full_output,
                output_truncated,
            });
        }
        if display.show_tool_results {
            print_tool_result(
                exit_code,
                duration_s,
                &display_body,
                !display.show_tool_calls,
            );
        }
        let tool_message = Message::tool(tool_call.id.clone(), result_content.clone());
        context::append(context_path, &tool_message).map_err(anyhow::Error::msg)?;
        if let Some(d) = data.as_deref_mut() {
            d.messages.push(tool_message);
        }
        last_tool_output = result_content;
    }

    let outcome = match outcome {
        Some(o) => o,
        None => {
            // The last tool result is already persisted in the JSONL; the summary
            // below is only for stderr visibility.
            let summary: String = last_tool_output.chars().take(500).collect();
            if !summary.is_empty() {
                eprintln!("gish: last tool result: {summary}");
            }
            eprintln!("gish: MAX_TURNS reached without final answer");
            Outcome::MaxTurns
        }
    };

    let after = context::load(context_path).map_err(anyhow::Error::msg)?;
    if context::context_system_hash(&after) != system_hash {
        eprintln!("gish: system message was modified during this run; review the context file");
    }

    Ok(outcome)
}

fn print_tool_result(
    exit_code: Option<i32>,
    duration_s: Option<f64>,
    body: &str,
    leading_blank: bool,
) {
    if leading_blank {
        eprintln!();
    }
    let total_chars = body.chars().count();
    let (preview, truncated) = truncate_display(body);
    if !preview.is_empty() {
        for line in preview.lines() {
            eprintln!("{line}");
        }
        if truncated {
            eprintln!(
                "[truncated shown_chars={} total_chars={}]",
                DISPLAY_MAX_CHARS, total_chars
            );
        }
        eprintln!();
    }
    let exit_text = exit_code
        .map(|c| c.to_string())
        .unwrap_or_else(|| "none".into());
    let duration_text = duration_s
        .map(|d| format!("{d:.2}s"))
        .unwrap_or_else(|| "none".into());
    eprintln!("exitcode={exit_text} duration={duration_text} chars={total_chars}");
    eprintln!();
}

fn format_seconds(v: f64) -> String {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn print_warnings(warnings: &[String]) {
    for warning in warnings {
        eprintln!("gish: {warning}");
    }
}

fn opt(value: Option<u64>) -> String {
    value.map(|v| v.to_string()).unwrap_or_else(|| "?".into())
}

/// Format a value as `word=value`, quoting when the value contains whitespace
/// or quotes and escaping newlines so each diagnostic stays on one line.
fn fmt_value(value: &str) -> String {
    if value.is_empty() {
        return "\"\"".into();
    }
    if value.chars().any(|c| c.is_whitespace() || c == '"') {
        let escaped = value
            .replace('\r', "")
            .replace('\n', "\\n")
            .replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        value.to_string()
    }
}

fn truncate_display(text: &str) -> (String, bool) {
    if text.chars().count() <= DISPLAY_MAX_CHARS {
        return (text.to_string(), false);
    }
    (text.chars().take(DISPLAY_MAX_CHARS).collect(), true)
}
