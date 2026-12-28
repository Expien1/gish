//! Agent loop: the only place that coordinates the provider and the shell tool.

use std::path::Path;

use crate::config::Config;
use crate::context;
use crate::provider::openai_compat::parse_shell_args;
use crate::provider::{ChatRequest, Provider};
use crate::shell::{self, ShellKind};
use crate::types::Message;

/// Maximum provider turns per run before giving up.
pub const MAX_TURNS: usize = 16;

/// How a loop run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Model produced a final text answer (already appended to JSONL).
    Final(String),
    /// `MAX_TURNS` was exhausted without a final answer.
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
    verbose: bool,
) -> anyhow::Result<Outcome> {
    let initial = context::load(context_path).map_err(anyhow::Error::msg)?;
    print_warnings(&initial.warnings);
    let system_hash = context::context_system_hash(&initial);

    let mut last_tool_output = String::new();
    let mut outcome = None;
    let shell_info = shell.model_description();

    for _turn in 0..MAX_TURNS {
        let loaded = context::load(context_path).map_err(anyhow::Error::msg)?;
        let request = ChatRequest {
            model: &config.provider.model,
            messages: &loaded.messages,
            reasoning_effort: config.provider.reasoning_effort.as_deref(),
            include_tools: true,
            max_tokens: config.provider.max_tokens,
            shell_info: &shell_info,
        };
        let response = provider.chat(&request).map_err(anyhow::Error::new)?;

        if verbose {
            if let Some(usage) = &response.usage {
                eprintln!(
                    "gish: usage prompt={} completion={} cache_hit={} cache_miss={}",
                    opt(usage.prompt_tokens),
                    opt(usage.completion_tokens),
                    opt(usage.cache_hit_tokens()),
                    opt(usage.cache_miss_tokens())
                );
            }
        }

        if response.tool_calls.is_empty() {
            let content = response.content.unwrap_or_default();
            let message =
                Message::assistant(Some(content.clone()), response.reasoning_content, None);
            context::append(context_path, &message).map_err(anyhow::Error::msg)?;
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

        let result_content = match parse_shell_args(&tool_call.function.arguments) {
            Ok(args) => match shell::run(shell, &args.command, args.timeout_s) {
                Ok(output) => output.tool_content(),
                Err(e) => format!("exit_code: -1\nstderr: gish: {e}"),
            },
            Err(_) => "exit_code: -1\nstderr: gish: invalid tool arguments".to_string(),
        };
        let tool_message = Message::tool(tool_call.id.clone(), result_content.clone());
        context::append(context_path, &tool_message).map_err(anyhow::Error::msg)?;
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

fn print_warnings(warnings: &[String]) {
    for warning in warnings {
        eprintln!("gish: {warning}");
    }
}

fn opt(value: Option<u64>) -> String {
    value.map(|v| v.to_string()).unwrap_or_else(|| "?".into())
}
