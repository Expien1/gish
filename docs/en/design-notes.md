# Design References and Tradeoffs

This file is the single home for gish's design sources and "why" rationale; behavior contracts live in the topic documents (index in [README](../../README.md#documentation-index)).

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
| Per-turn reload | Reloading JSONL every turn exercises the `reasoning_content`/`tool_calls` round-trip for real and stays in sync with manual edits | [architecture.md](architecture.md) |
| Output truncation | Middle truncation preserves both start and trailing errors; full output saved to a temp file; threshold configurable via `[runtime] max_tool_result_chars` (default 20000 chars, `0` disables); no ANSI/binary cleanup to stay minimal | [shell.md](shell.md) |
| Turn limit | Large finite default (`max_turns = 1024`) caps runaway loops and accidental request floods while leaving normal tasks unaffected; `0` opts into unlimited; no price table for cost limits—users compute cost from JSON `usage` | [config.md](config.md), [json.md](json.md) |
| Auto compaction/memory | Not built in: avoids hidden state changes and unpredictability; relies on per-result truncation and manual context editing | — |
| stdout/stderr and colors | stdout carries only requested content (pipeable, real-time plain text); diagnostics all go to stderr colored by severity; reasoning is dim while tool results use a darker faint gray so they stay distinguishable; colors have no third-party dependency, default to stream TTY detection, try enabling VT on Windows | [cli.md](cli.md), [style.rs](../../src/style.rs) |
| Structured output | `--format json` directly reuses OpenAI-native message/usage fields, dropping custom envelopes; one object at the end with errors kept off stdout; JSON is never streamed because a single JSON object must be printed at once | [json.md](json.md) |
| Streaming | Sync blocking SSE reading with `ureq` (no async/tokio), plain-text only (JSON requires buffering), no `stream_options`/usage (JSON-only feature), tool calls buffered until stream end, JSON-response fallback, partial stdout on interruption with no partial append; incremental output is plain text's job | [cli.md](cli.md), [limitations.md](limitations.md) |
| Provider adaptation | `[provider]` flat passthrough + extra `headers` + unknown-field preservation (`#[serde(flatten)] extra` at message/tool-call/function levels) handles vendor switches without code or new deps; vendor fragments live in `templates/providers/` as documentation, not code presets | [config.md](config.md), [context.md](context.md), [templates/providers/](../../templates/providers/) |
| No built-in vendor defaults | `base_url`/`model` are required; gish does not bind to any vendor; `--init` leaves required `[provider]` fields active and empty and keeps other defaults explicit; there is no `preset` table (templates are docs) | [config.md](config.md) |
| Hand-written config parser | No TOML crate: a small predictable one-line subset (strings/booleans/numbers/arrays/inline tables) keeps dependencies minimal; unsupported syntax errors with line numbers | [config.md](config.md) |
| Config layering | Per-key inheritance, shallow map replacement, empty strings mean "unset", booleans/`max_turns=0` override, no deletion syntax: predictable layering without null sentinels; `--print-request`/`--dry-run` expose the merged result | [config.md](config.md) |
| Config and keys | Four tables grouped by owner; no `--api-key` so keys stay out of shell history; config follows XDG; `api_key` is obfuscated and written back by default to reduce plaintext leaks and cross-machine reuse (not encryption) | [config.md](config.md) |
| Previews | `--print-request` (current context) and `--dry-run` (first request with input) share the real request builder and never write files/send requests; separate commands make read-only planning explicit without overloading one flag | [cli.md](cli.md) |
| Pure request assembly + output sink | `build_request_body`/`prepare` are pure and shared by send + previews; `RunOutput` isolates output modes/streaming state from the loop so new output features do not branch the agent loop | [architecture.md](architecture.md) |
| Append and atomic rewrites | Appending uses `OpenOptions::append + sync_all` (avoids Windows rename file-lock issues); repair/config write-backs use temp file + rename; reader threads merge stdout/stderr into one channel with a 200 ms drain timeout so background grandchildren cannot hang gish | [architecture.md](architecture.md) |
| CLI plumbing | `-nt` is mapped to `--no-tools` before argh parsing (short options are single-character); paired on/off flags (`--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tools`/`--no-tools`) give CLI tri-state overrides so config booleans can be overridden in both directions; conflicting pairs are usage errors; usage errors show one hint line instead of dumping full help | [cli.md](cli.md) |
| No signal handling | No `ctrlc`/`libc` dependency or cleanup hooks; Ctrl+C relies on OS defaults and its consequences are documented; adding graceful interruption would require new dependencies/FFI and platform-specific tests | [limitations.md](limitations.md#interruption-ctrlc--sigint) |

## Not adopted

- **FreeHand's editable transcript / image insertion / per-turn footer**: letting the model edit context risks self-modification; a permanent footer consumes input, so output is opt-in.
- **pi's multiple tools, skills, project trust, automatic compaction**: keep the tool set and dependencies minimal; shell or manual context editing replaces them.
- **Anthropic/Responses protocol features, multi-provider abstraction, preset tables, and `max_cost_usd`**: only OpenAI Chat Completions is implemented; price tables go stale; provider adaptation stays configuration-only (passthrough + templates).
- **Async runtime / streaming JSON / graceful signal handling**: sync `ureq` and text-only streaming cover the one-shot CLI model; JSON must be a single object; signal handlers would add dependencies/FFI against the minimal-dependency rule.
