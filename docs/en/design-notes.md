# Design References and Tradeoffs

This file records gish's design sources and rationale (the "why") only; for behavior contracts see the topic documents (index in [README](../../README.md#documentation-index)).

## References

| Source | Borrowed ideas |
|---|---|
| [microsoft/FreeHand](https://github.com/microsoft/FreeHand) | Minimal prompt, single shell tool, model-chosen timeouts, editable context file, `max_turns`/output truncation defaults |
| [earendil-works/pi](https://github.com/earendil-works/pi) | Modular minimal system prompt, tool details in schema, output truncation, optional `maxTurns` (no default limit), automatic context compression |
| OpenAI Chat Completions / DeepSeek facts | `reasoning_content` replay requirement, `usage` cache fields (including the OpenAI nested shape), `tools`/`tool_calls` format; see [SPEC.md: Provider](SPEC.md#9-provider-openai-compatible-format) and [context.md](context.md) |
| Persona Persistence Attacks paper | Cross-session risk of a model modifying its own persistent identity file; gish only provides a system-hash visibility check |

## Main tradeoffs

| Design point | Choice and rationale | Contract |
|---|---|---|
| Default system prompt | Tool-agnostic minimal paragraph: 4 tasks × 2 prompts × 4 runs (32 runs) both scored 16/16 with no difference in tool-calling behavior; tool info comes from the `tools` schema, avoiding prompt contradiction under `--no-tools` and saving tokens | [context.md](context.md) |
| Tool and timeout | Keep only the generic `shell` with a model-provided `timeout_s`: fixed short timeouts invite polling, and shell can do all reads/writes/execution; `-nt/--no-tools` turns tools off completely | [shell.md](shell.md) |
| Shell info and environment | Tool description includes `Current shell: <path> (<type>).` and the path is written back: the model knows the shell on turn one, and the prefix stays stable for cache hits; cwd is not injected (would vary per directory and hurt cache hits) and can be queried by the model | [shell.md](shell.md), [config.md](config.md) |
| Context and repair | Single editable JSONL (API-native message form); loading only deletes definitely unusable content and `[repair]` can disable it: avoids accidental data loss; editing context is not part of the main model loop; system hash only warns (visibility, not a sandbox) | [context.md](context.md) |
| Output truncation | Middle truncation preserves both start and trailing errors; full output saved to a temp file; no ANSI/binary cleanup or configurable threshold to stay minimal | [shell.md](shell.md) |
| Turn limit | Unlimited by default (small fixed limits truncate complex tasks), optional positive limit for unattended runs; no price table for cost limits—users compute cost from JSON `usage` | [config.md](config.md), [json.md](json.md) |
| Auto compaction/memory | Not built in: avoids hidden state changes and unpredictability; relies on per-result truncation and manual context editing | — |
| stdout/stderr and colors | stdout carries only requested content (pipeable, real-time plain text); diagnostics all go to stderr colored by severity; colors have no third-party dependency, default to stream TTY detection, try enabling VT on Windows | [cli.md](cli.md) |
| Structured output | `-j/--json` directly reuses OpenAI-native message/usage fields, dropping custom envelopes; one object at the end with errors kept off stdout | [json.md](json.md) |
| Config and keys | Four tables grouped by owner; no `--api-key` so keys stay out of shell history; config follows XDG; `api_key` is obfuscated and written back by default to reduce plaintext leaks and cross-machine reuse (not encryption) | [config.md](config.md) |

## Not adopted

- **FreeHand's editable transcript / image insertion / per-turn footer**: letting the model edit context risks self-modification; a permanent footer consumes input, so output is opt-in.
- **pi's multiple tools, skills, project trust, automatic compaction**: keep the tool set and dependencies minimal; shell or manual context editing replaces them.
- **Anthropic/Responses protocol features and `max_cost_usd`**: only OpenAI Chat Completions is implemented; price tables go stale.
