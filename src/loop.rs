//! Agent loop: the only place that coordinates the provider and the shell tool.

use std::path::Path;

use crate::config::{Config, ToolOutputMode};
use crate::context;
use crate::tools::parse_shell_args;
use crate::provider::{ChatRequest, Provider};
use crate::shell::{self, ShellKind};
use crate::style::{BOLD_CYAN, DIM, Styler, YELLOW};
use crate::types::{Message, Usage};

/// Effective stdout output behavior (CLI merged with `[output]` config).
#[derive(Debug, Clone, Copy)]
pub struct OutputOptions {
    /// Output JSON instead of plain text.
    pub json: bool,
    /// Tool output granularity.
    pub tools: ToolOutputMode,
    /// Include model reasoning in output.
    pub thinking: bool,
    /// Resolved ANSI styling for stdout/stderr.
    pub style: Styler,
}

/// Data collected for JSON output: model-generated messages of this run and
/// aggregated token usage across turns.
#[derive(Debug, Default)]
pub struct JsonCollector {
    /// New model-generated messages (assistant/tool) in OpenAI format.
    pub messages: Vec<Message>,
    /// Sum of `prompt_tokens` over turns that reported usage.
    pub prompt_tokens: Option<u64>,
    /// Sum of `completion_tokens` over turns that reported usage.
    pub completion_tokens: Option<u64>,
    /// Sum of `prompt_cache_hit_tokens` over turns that reported it.
    pub cache_hit_tokens: Option<u64>,
    /// Sum of `prompt_cache_miss_tokens` over turns that reported it.
    pub cache_miss_tokens: Option<u64>,
}

impl JsonCollector {
    fn add_usage(&mut self, usage: &Usage) {
        add_opt(&mut self.prompt_tokens, usage.prompt_tokens);
        add_opt(&mut self.completion_tokens, usage.completion_tokens);
        add_opt(&mut self.cache_hit_tokens, usage.cache_hit_tokens());
        add_opt(&mut self.cache_miss_tokens, usage.cache_miss_tokens());
    }
}

fn add_opt(slot: &mut Option<u64>, value: Option<u64>) {
    if let Some(v) = value {
        *slot = Some(slot.unwrap_or(0).saturating_add(v));
    }
}

/// How a loop run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Model produced a final text answer (already appended to JSONL).
    Final(String),
    /// Configured `max_turns` was exhausted without a final answer.
    MaxTurns,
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
    output: OutputOptions,
    mut collector: Option<&mut JsonCollector>,
) -> anyhow::Result<Outcome> {
    let repair = context::Repair {
        invalid_lines: config.repair.invalid_lines,
        tool_pairing: config.repair.tool_pairing,
    };
    let initial = context::load(context_path, &repair).map_err(anyhow::Error::msg)?;
    print_warnings(&initial.warnings, &output.style);
    let system_hash = context::context_system_hash(&initial);
    if !config.runtime.enable_tools
        && initial.messages.iter().any(|m| {
            m.role == "tool" || m.tool_calls.as_ref().is_some_and(|calls| !calls.is_empty())
        })
    {
        eprintln!(
            "{}",
            output.style.paint_stderr(
                YELLOW,
                "gish: tools are disabled but the context contains tool messages; providers may reject them"
            )
        );
    }

    let mut last_tool_output = String::new();
    let mut outcome = None;
    let shell_info = shell.model_description();
    let max_turns = config.runtime.max_turns;

    let mut turn_index = 0usize;
    loop {
        if let Some(limit) = max_turns
            && turn_index >= limit as usize
        {
            break;
        }
        turn_index += 1;

        let loaded = context::load(context_path, &repair).map_err(anyhow::Error::msg)?;
        let request = ChatRequest {
            model: &config.provider.model,
            messages: &loaded.messages,
            reasoning_effort: config.provider.reasoning_effort.as_deref(),
            enable_tools: config.runtime.enable_tools,
            max_tokens: config.provider.max_tokens,
            shell_info: &shell_info,
            body_extras: &config.provider.body_extras,
        };
        let response = provider.chat(&request).map_err(anyhow::Error::new)?;
        if let Some(usage) = &response.usage
            && let Some(c) = collector.as_deref_mut()
        {
            c.add_usage(usage);
        }

        // In plain text mode, reasoning is emitted as soon as the response arrives.
        if !output.json
            && output.thinking
            && let Some(reasoning) = response.reasoning_content.as_deref()
        {
            emit_stdout(&output.style, Some(DIM), reasoning);
        }

        if !config.runtime.enable_tools && !response.tool_calls.is_empty() {
            eprintln!(
                "{}",
                output.style.paint_stderr(
                    YELLOW,
                    "gish: tool_calls returned but tools are disabled; ignoring them"
                )
            );
        }
        if response.tool_calls.is_empty() || !config.runtime.enable_tools {
            let content = response.content.unwrap_or_default();
            let reasoning = response.reasoning_content;
            let mut message = Message::assistant(Some(content.clone()), reasoning.clone(), None);
            message.extra = response.extra.clone();
            context::append(context_path, &message).map_err(anyhow::Error::msg)?;
            if let Some(c) = collector.as_deref_mut() {
                let shown_reasoning = if output.thinking { reasoning } else { None };
                let mut shown = Message::assistant(Some(content.clone()), shown_reasoning, None);
                shown.extra = response.extra;
                c.messages.push(shown);
            }
            outcome = Some(Outcome::Final(content));
            break;
        }

        if response.tool_calls.len() > 1 {
            eprintln!(
                "{}",
                output.style.paint_stderr(
                    YELLOW,
                    "gish: multiple tool_calls returned; only the first is executed"
                )
            );
        }
        let tool_call = response
            .tool_calls
            .into_iter()
            .next()
            .expect("non-empty tool_calls");
        let reasoning = response.reasoning_content;
        let mut assistant = Message::assistant(None, reasoning.clone(), Some(vec![tool_call.clone()]));
        assistant.extra = response.extra.clone();
        context::append(context_path, &assistant).map_err(anyhow::Error::msg)?;
        if let Some(c) = collector.as_deref_mut()
            && output.tools != ToolOutputMode::Off
        {
            let mut shown = Message::assistant(
                None,
                if output.thinking { reasoning } else { None },
                Some(vec![tool_call.clone()]),
            );
            shown.extra = response.extra;
            c.messages.push(shown);
        }

        let parsed = parse_shell_args(&tool_call.function.arguments);
        if !output.json && output.tools != ToolOutputMode::Off {
            match &parsed {
                Ok(args) => emit_stdout(&output.style, Some(BOLD_CYAN), &args.command),
                Err(_) => emit_stdout(
                    &output.style,
                    Some(BOLD_CYAN),
                    &tool_call.function.arguments,
                ),
            }
        }

        let result_content = match parsed {
            Ok(args) => match shell::run(shell, &args.command, args.timeout_s) {
                Ok(output) => output.tool_content(),
                Err(e) => format!("gish: {e}\n[exit: -1]"),
            },
            Err(_) => "gish: invalid tool arguments\n[exit: -1]".to_string(),
        };
        if !output.json && output.tools == ToolOutputMode::All {
            emit_stdout(&output.style, Some(DIM), &result_content);
        }
        let tool_message = Message::tool(tool_call.id.clone(), result_content.clone());
        context::append(context_path, &tool_message).map_err(anyhow::Error::msg)?;
        if let Some(c) = collector.as_deref_mut()
            && output.tools == ToolOutputMode::All
        {
            c.messages.push(tool_message);
        }
        last_tool_output = result_content;
    }

    let outcome = match outcome {
        Some(o) => o,
        None => {
            let summary: String = last_tool_output.chars().take(500).collect();
            if !summary.is_empty() {
                eprintln!(
                    "{}",
                    output
                        .style
                        .paint_stderr(DIM, &format!("gish: last tool result: {summary}"))
                );
            }
            eprintln!(
                "{}",
                output
                    .style
                    .paint_stderr(YELLOW, "gish: MAX_TURNS reached without final answer")
            );
            Outcome::MaxTurns
        }
    };

    let after = context::load(context_path, &repair).map_err(anyhow::Error::msg)?;
    if context::context_system_hash(&after) != system_hash {
        eprintln!(
            "{}",
            output.style.paint_stderr(
                YELLOW,
                "gish: system message was modified during this run; review the context file"
            )
        );
    }

    Ok(outcome)
}

/// Print a plain-text stdout block (optionally styled) with a trailing newline.
fn emit_stdout(style: &Styler, code: Option<&str>, text: &str) {
    if text.is_empty() {
        return;
    }
    let rendered = match code {
        Some(code) => style.paint_stdout(code, text),
        None => text.to_string(),
    };
    print!("{rendered}");
    if !text.ends_with('\n') {
        println!();
    }
}

fn print_warnings(warnings: &[String], style: &Styler) {
    for warning in warnings {
        eprintln!(
            "{}",
            style.paint_stderr(YELLOW, &format!("gish: {warning}"))
        );
    }
}
