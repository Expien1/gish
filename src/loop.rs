//! Agent loop: the only place that coordinates the provider and the shell tool.

use crate::config::{Config, ToolOutputMode};
use crate::context::{self, ContextStore};
use crate::output::RunOutput;
use crate::provider::sse::Delta;
use crate::provider::{ChatRequest, Provider};
use crate::shell::{self, ShellKind};
use crate::style::{Styler, YELLOW};
use crate::tools::parse_shell_args;
use crate::types::Message;

/// How a loop run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Model produced a final text answer (already appended to JSONL).
    Final(String),
    /// Configured `max_turns` was exhausted without a final answer.
    MaxTurns,
}

/// Run the agent loop against `store` (the context file or an in-memory snapshot).
///
/// Every turn reloads the context so serialization/deserialization of
/// `reasoning_content` and `tool_calls` is exercised on every request.
pub fn run(
    provider: &dyn Provider,
    store: &mut ContextStore,
    config: &Config,
    shell: &ShellKind,
    output: &mut RunOutput<'_>,
) -> anyhow::Result<Outcome> {
    let repair = context::Repair {
        invalid_lines: config.repair.invalid_lines,
        tool_pairing: config.repair.tool_pairing,
    };
    let initial = store.load(&repair).map_err(anyhow::Error::msg)?;
    print_warnings(&initial.warnings, output.style());
    let system_hash = context::context_system_hash(&initial);
    if !config.runtime.enable_tools
        && initial.messages.iter().any(|m| {
            m.role == "tool" || m.tool_calls.as_ref().is_some_and(|calls| !calls.is_empty())
        })
    {
        eprintln!(
            "{}",
            output.style().paint_stderr(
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

        let loaded = store.load(&repair).map_err(anyhow::Error::msg)?;
        let request = ChatRequest {
            model: &config.provider.model,
            messages: &loaded.messages,
            enable_tools: config.runtime.enable_tools,
            shell_info: &shell_info,
            body_extras: &config.provider.body_extras,
            stream: output.stream(),
        };
        output.begin_response();
        let response = if output.stream() {
            provider.chat_stream(&request, &mut |delta| match delta {
                Delta::Content(text) => output.content_delta(text),
                Delta::Reasoning(text) => output.reasoning_delta(text),
                _ => {}
            })
        } else {
            provider.chat(&request)
        }
        .map_err(anyhow::Error::new)?;
        if output.stream() {
            output.finish_response();
        }
        if let Some(usage) = &response.usage {
            output.usage(usage);
        }

        // In plain text mode (non-streaming), reasoning is emitted after the response arrives.
        if !output.stream()
            && let Some(reasoning) = response.reasoning_content.as_deref()
        {
            output.reasoning(reasoning);
        }

        if !config.runtime.enable_tools && !response.tool_calls.is_empty() {
            eprintln!(
                "{}",
                output.style().paint_stderr(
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
            store.append(&message).map_err(anyhow::Error::msg)?;
            let shown_reasoning = if output.thinking() { reasoning } else { None };
            let mut shown = Message::assistant(Some(content.clone()), shown_reasoning, None);
            shown.extra = response.extra;
            output.message(shown);
            outcome = Some(Outcome::Final(content));
            break;
        }

        if response.tool_calls.len() > 1 {
            eprintln!(
                "{}",
                output.style().paint_stderr(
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
        let mut assistant =
            Message::assistant(None, reasoning.clone(), Some(vec![tool_call.clone()]));
        assistant.extra = response.extra.clone();
        store.append(&assistant).map_err(anyhow::Error::msg)?;
        if output.tools() != ToolOutputMode::Off {
            let mut shown = Message::assistant(
                None,
                if output.thinking() { reasoning } else { None },
                Some(vec![tool_call.clone()]),
            );
            shown.extra = response.extra;
            output.message(shown);
        }

        let parsed = parse_shell_args(&tool_call.function.arguments);
        output.tool_call(match &parsed {
            Ok(args) => &args.command,
            Err(_) => &tool_call.function.arguments,
        });

        let result_content = match parsed {
            Ok(args) => match shell::run(
                shell,
                &args.command,
                args.timeout_s,
                config.runtime.max_tool_result_chars,
            ) {
                Ok(output) => output.tool_content(),
                Err(e) => format!("gish: {e}\n[exit: -1]"),
            },
            Err(_) => "gish: invalid tool arguments\n[exit: -1]".to_string(),
        };
        output.tool_result(&result_content);
        let tool_message = Message::tool(tool_call.id.clone(), result_content.clone());
        store.append(&tool_message).map_err(anyhow::Error::msg)?;
        if output.tools() == ToolOutputMode::All {
            output.message(tool_message);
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
                    output.style().paint_stderr(
                        crate::style::DIM,
                        &format!("gish: last tool result: {summary}")
                    )
                );
            }
            eprintln!(
                "{}",
                output
                    .style()
                    .paint_stderr(YELLOW, "gish: MAX_TURNS reached without final answer")
            );
            Outcome::MaxTurns
        }
    };

    let after = store.load(&repair).map_err(anyhow::Error::msg)?;
    if context::context_system_hash(&after) != system_hash {
        eprintln!(
            "{}",
            output.style().paint_stderr(
                YELLOW,
                "gish: system message was modified during this run; review the context file"
            )
        );
    }

    Ok(outcome)
}

fn print_warnings(warnings: &[String], style: &Styler) {
    for warning in warnings {
        eprintln!(
            "{}",
            style.paint_stderr(YELLOW, &format!("gish: {warning}"))
        );
    }
}
