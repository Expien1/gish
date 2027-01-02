# gish Implementation Requirements

**Language**: Rust (edition 2024+)  
**Provider**: OpenAI Chat Completions-compatible endpoints (DeepSeek is the tested reference)  
**Only persistent state**: the context JSONL file (default `gish.jsonl`, set with `-c/--context`)

This document defines requirements and design constraints; topic documents are the single source of truth for exact contracts—details are not repeated here:

| Topic | Single source of truth |
|---|---|
| CLI options, conflicts, input, colors, exit codes, errors | [cli.md](cli.md) |
| Config lookup/layering/fields/passthrough/template/api_key obfuscation | [config.md](config.md) |
| Context JSONL format, repair rules, system hash mechanism | [context.md](context.md) |
| Shell tool contract, timeout, truncation, shell resolution | [shell.md](shell.md) |
| JSON/JSONL output schemas and filter rules | [json.md](json.md) |
| Module responsibilities, dependency direction, data flow | [architecture.md](architecture.md) |
| Test layers and check commands | [testing.md](testing.md) |
| Design references and tradeoff rationale | [design-notes.md](design-notes.md) |

## 1. Project Overview

gish is a single-command terminal agent harness: the persistent state is one editable plain-text JSONL file; users (or external tools) supply input, the model observes or changes the environment through the single `shell` tool, and gish appends assistant messages and tool results back to the same JSONL, with final output on stdout. Users retain full edit rights over the JSONL.

**Success criteria**: single binary, zero runtime dependencies beyond the allow list; low friction from typing a command to the model's first response; pipe-friendly stdout; shell loop works on Linux/macOS/Windows (PowerShell 5.1 and 7+); OpenAI-compatible providers usable via configuration only (passthrough, headers, endpoint; no code changes).

**Non-goals (explicitly not doing)**: multi-provider protocol translation (Anthropic Messages/Gemini native/Responses); parallel tool calls; built-in extension mechanism; sandbox/approval flow; session database/recovery; TUI; automatic context compaction; automatic AGENTS.md/SYSTEM.md loading; cost/budget control; JSON streaming; signal/interruption handlers.

## 2. Architecture and Data Flow

High-level flow:

```text
Context JSONL (only persistent state)
  → config resolve + CLI overrides (+ warnings)
  → action/preview branches (--init / --obfuscate-key / --version / --print-request / --dry-run)
  → input handling / load messages and apply [repair]
  → Agent loop (coordinates provider and shell; reloads JSONL from disk every turn; non-stream or SSE stream)
  → stdout prints user-selected content; stderr prints all diagnostics
```

Module boundaries, dependency direction, and the detailed flow live in [architecture.md](architecture.md) (single source). Hard constraints: `shell.rs` has no HTTP/JSON/CLI dependency and is independently testable; `loop.rs` is the only module calling both provider and shell; previews reuse the real request builder and never perform write-backs or send requests.

## 3. Dependency Constraints

### 3.1 Allowed Runtime Dependencies

| crate | Version | Feature | Purpose |
|---|---|---|---|
| `ureq` | 3.x | `default-features = false`, `features = ["rustls", "json"]` | HTTP (blocking, including SSE body reading); **do not use `rustls-no-provider`** (missing root certs panics); `rustls` currently pulls in `aws-lc-rs` |
| `serde` | 1.x | `features = ["derive"]` | Serialization |
| `serde_json` | 1.x | `default-features = false`, `features = ["alloc"]` | JSON |
| `argh` | 0.1.x | default | CLI parsing |
| `anyhow` | 1.x | default | Error handling |
| `machine-uid` | 0.6.x | default | Read local `machine_id` (api_key obfuscation) |
| `sha2` | 0.11.x | `default-features = false`, `features = ["alloc"]` | SHA-256 |
| `base64` | 0.23.x | `default-features = false`, `features = ["alloc"]` | Base64URL |

**Forbidden**: `tokio`, `reqwest`, `hyper`, `clap`, `duct`, `ctrlc`/`libc`, any agent framework, any shell-detection crate, vector databases, session storage libraries.

### 3.2 Required `Cargo.toml` Configuration

```toml
[profile.release]
lto = true
strip = true
codegen-units = 1
```

## 4. Context JSONL Specification

JSONL is gish's only persistent state: line 1 must be `role: "system"`, followed by `user`/`assistant`/`tool`; assistant `tool_calls` and `reasoning_content` must be preserved and replayed completely; unknown provider fields at message level and inside `tool_calls`/`function` objects are preserved verbatim (`#[serde(flatten)] extra`) and replayed on later requests; `[repair]` controls load-time auto-repair (by default deletes definitely unusable content and writes back atomically; when disabled, errors with exit 1 and leaves the file unchanged). Context loading must also support a **read-only mode** that applies repairs in memory only (used by `--dry-run`). See [context.md](context.md) for full format, fields, repair rules, and system hash.

### 4.3 `reasoning_content` Replay Requirement

**Fact (not a design choice)**: in DeepSeek thinking mode, requests carrying `tools` must replay the complete `reasoning_content` of every historical assistant message (even if that turn made no tool call); otherwise HTTP 400 may occur.

Requirements: the message struct includes `reasoning_content: Option<String>` (`skip_serializing_if = "Option::is_none"`); after JSONL deserialization it is placed verbatim into the next request; returning `reasoning_content` from the model without saving it is an implementation bug.

The tool schema is generated in code (`tools.rs`) and never stored in JSONL, so editing context cannot widen the model's capability boundary.

### 4.5 Initialization

`gish --init` creates the context (never overwriting an existing file) and a `gish.toml` template (existing file kept with a warning); system prompt sources and conflict rules are in [cli.md](cli.md); template contents are in [config.md](config.md); the default prompt is tool-agnostic and minimal (tool capability comes from the request's `tools` schema), and users may freely edit line 1. The `--init` config template contains only the required `[provider]` fields as active empty values plus explicit defaults for `[runtime]`/`[output]`/`[repair]` (including `stream = false`); provider-specific optional fields live in `templates/providers/` (documentation fragments, each linking its official docs and verified date).

## 5. CLI Interface

CLI options, short forms, input sources, conflicts, `--help` categories, preview modes (`--print-request`, `--dry-run`), output and color semantics, exit codes, and error messages are all defined in [cli.md](cli.md) as the single source.

Requirement constraints:

- a run accepts only one input source; `stdout` outputs only user-selected content; all diagnostics go only to `stderr`;
- exit codes: 0=success (including previews/actions/no pending input), 1=runtime error (including stream interruption), 2=config/usage error, 3=`max_turns` reached, 4=provider HTTP non-2xx;
- usage errors print the first error line plus a single dim `Try 'gish --help' for usage.` hint (never the full help); `--init` notices end with `(see \`gish --help\`)`; full help only for `-h/--help`;
- CLI output/tool options are tri-state and override config in both directions: `--format <text|json|jsonl>`, `--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output <off|call_only|all>`, `--tools`/`--no-tools`, `--save`/`--no-save`; contradictory pairs are usage errors; streaming (`-s/--stream` or `[output] stream = true`) is plain-text only and conflicts with structured JSON/JSONL output (`--format json`/`jsonl` or `[output] format = "json"`/`"jsonl"`); `--metadata-output` requires effective `json` output;
- `--print-request` previews the current context without input/repair writes; `--dry-run` includes pending input and applies repair in memory only; both are side-effect free and share the real request builder.

## 6. Configuration

Config sources/layers, four-table (`[provider]`/`[runtime]`/`[output]`/`[repair]`) fields, passthrough/headers/endpoint, template/defaults, shell path write-back, and `api_key` obfuscation format/algorithm/threat model are all defined in [config.md](config.md) as the single source.

Requirement constraints:

- `--config <path>` uses built-in defaults + that file only; otherwise layers are built-in defaults → user config → nearest project `gish.toml`; keys inherit and override independently (empty strings mean "unset"; booleans/`max_turns=0` override; maps merge per key with shallow replacement; no deletion syntax); unknown sections or unknown keys in `[runtime]`/`[output]`/`[repair]` or invalid values exit 2 (unknown `[provider]` keys are passthrough);
- no built-in vendor defaults: `base_url` (unless `endpoint` is set) and `model` are required when a run would send a request; `reasoning_effort`, `max_tokens`, `thinking`, etc. are ordinary passthrough keys with no gish-side validation; `endpoint` overrides `base_url` and `base_url` query strings are preserved;
- API key is read only from config (no env vars, no `--api-key`, never written to JSONL/stdout/logs); plaintext keys are obfuscated and written back to the supplying config file per `[runtime] obfuscate_api_key`; missing key exits 2 without sending a request (no pending input does not require a key);
- `max_turns` defaults to 1024 (`0` = unlimited; guards against runaway loops); `max_tool_result_chars` defaults to 20000 (`0` = no truncation); `enable_tools = false` omits `tools`/`tool_choice` and degrades to plain-text chat; `save_context` defaults to true (`false` keeps the run in memory and writes no context changes); `stream = false` by default; CLI flags override config per key in either direction (unset = inherit); `--format` overrides `format`, `--tool-output` overrides `tools`, `--color` overrides `color`;
- `[repair] invalid_lines` / `tool_pairing` both default to `true`; when disabled, loading errors with exit 1 and leaves the file untouched;
- config parser supports only the documented one-line TOML subset (no TOML crate); unsupported syntax errors with line numbers.

## 7. Input Handling

Input sources (`--input`, positional args, piped stdin—exactly one; existing file path read in full, else literal text), append-user semantics, no-input behavior, and error messages are in [cli.md](cli.md). `--init` resolves its system prompt with the same rules (`--input` cannot be combined with `--init`). `--print-request` does not accept input; `--dry-run` does and appends it in memory only.

## 8. Shell Tool Contract

The single `shell` tool schema (hard-coded in `tools.rs`), parameters and timeout semantics, merged output and middle truncation, timeout process-tree kill, shell resolution, and the PowerShell 5.1 UTF-8 layer are in [shell.md](shell.md).

Requirement constraints: out-of-range `timeout_s` is rejected without running the command; timeouts leave no orphan processes (Unix own process group + group kill; Windows `taskkill /T /F`); non-zero exit codes are normal results (model-visible), and only argument validation or spawn failure yields an error tool result; the tool description includes stable `Current shell: <absolute path> (<type>).`; Ctrl+C has no signal handling (documented consequences in [limitations.md](limitations.md)).

## 9. Provider: OpenAI-Compatible Format

### 9.1 Request Construction

`POST {endpoint}` or `POST {base_url}/chat/completions` (query string on `base_url` preserved); headers `Authorization: Bearer <api_key>`, `Content-Type: application/json`, plus user `headers` (gish-managed header names filtered with a warning). The body contains the gish-owned fields `model`, `messages`, `stream` (from the effective streaming setting), `tool_choice: "auto"`, `tools: [shell schema]` (the last two omitted when `enable_tools=false`), plus all `[provider]` passthrough keys merged at the top level (e.g. `reasoning_effort`, `max_tokens`, `thinking`, `temperature`). Gish-owned body keys (`messages`, `tools`, `tool_choice`, `stream`) cannot be overridden by passthrough. Request assembly must be pure and single-sourced (`build_request_body` + `prepare`) so the send path and `--print-request`/`--dry-run` use identical construction.

### 9.2 Response Parsing

- `choices[0].message`'s `content` / `reasoning_content` / `tool_calls` are saved as-is (missing fields omitted); unknown fields at message and tool-call/function levels are preserved in `extra`; when `tool_calls` is non-empty only the first is taken, others are ignored with a stderr warning.
- Invalid `function.arguments` or missing `command`: inject tool result `gish: invalid tool arguments\n[exit: -1]` and continue the loop without aborting.
- `usage` supports both DeepSeek top-level `prompt_cache_hit_tokens`/`prompt_cache_miss_tokens` and OpenAI nested `prompt_tokens_details.cached_tokens` (mapped to hit/miss).
- Non-2xx returns `ProviderError::Http` (exit 4); invalid response returns `ProviderError::Parse` (exit 1); transport errors exit 1. Response diagnostics clip to the first 500 characters.

### 9.3 Streaming (SSE)

Streaming is synchronous (blocking body reader on `ureq`, no async runtime) and plain-text output only. The transport parses SSE lines/chunks (`provider/sse.rs`), accumulates deltas (`content`, `reasoning_content`, fragmented `tool_calls` by index, `usage`, unknown delta fields) into the same `ChatResponse` shape, and forwards deltas to the loop/output sink. Requirements: `[DONE]` may be missing (EOF terminates); comments (`: ping`) and non-data fields are ignored; multi-line `data:` joined; a `{"error":...}` chunk in an HTTP 200 stream is a parse error (exit 1); an `application/json` response falls back to normal non-stream parsing; tool calls are buffered until stream end; interrupted streams never append a partial assistant message; `stream_options`/usage is not requested automatically.

## 10. Agent Loop

Loop implementation and data flow are in [architecture.md](architecture.md); required behavior:

- **Reload JSONL every turn** as `messages` (from disk, or from an in-memory snapshot under `save_context = false`), ensuring the `reasoning_content`/`tool_calls`/`extra` round-trip runs for real each turn and stays in sync with manual edits.
- Appending uses `OpenOptions::append + sync_all` (avoids Windows rename locking); assistant/tool lines follow [context.md](context.md) format.
- Streaming turns call `provider.chat_stream` and forward `Content`/`Reasoning` deltas to `RunOutput` (which manages styles, flushing, newline and streamed-content tracking); non-streaming turns call `provider.chat`; both produce the same `ChatResponse` shape for the rest of the loop.
- Plain-text replies append an assistant line and finish; non-empty tool_calls executes only the first, appends assistant(tool_calls) + tool line, and continues.
- Tools disabled (`enable_tools=false` or `-nt`): requests omit tools and the loop ends after one turn; if the server still returns `tool_calls`, warn on stderr and ignore; if context contains old tool messages, warn at startup (file untouched).
- Reaching a positive `max_turns` limit stops requesting; existing context is kept, stderr prints a last-tool-result summary and warning, exit 3 (JSON/JSONL modes output collected messages; JSON also outputs usage with metadata).
- At run end, reload line 1 and compare its hash; changes only warn (see [11](#11-system-integrity-check)).

## 11. System Integrity Check

At run start, record the FNV-1a 64-bit hash of the canonical JSON of line 1; reload and compare at run end. On mismatch, stderr prints `gish: system message was modified during this run; review the context file`; nothing is restored or blocked. Mechanism in [context.md](context.md).

Rationale: the Persona Persistence Attacks paper treats "a model modifying its own persistent identity file" as a cross-session attack surface; gish's single-file architecture is a minimal version, and the hash check only provides **visibility**, not a sandbox.

## 12. Error Handling and Output Styling

Error categories, exit codes, and error messages are single-sourced in [cli.md](cli.md), [context.md](context.md), [config.md](config.md), and [shell.md](shell.md). Principles:

- Cannot continue → error (stderr red, non-zero exit); can continue/degrade/auto-repair → warning (yellow, usually exit 0, `max_turns` is the exit-3 exception); normal results/status use the default color; hints and reasoning use dim; tool results use faint gray (darker than dim, distinct from reasoning); tool calls use cyan; final answer uses the default color.
- Context repair follows `[repair]` switches or errors; missing `api_key`/`base_url`/`model` sends no request; tool execution failures are model-visible tool results, not stderr diagnostics.
- Usage errors print a single dim hint line instead of the full help; `--help` is the only path that prints full help.

## 13. Test Requirements

Test layers, coverage, and commands are in [testing.md](testing.md) (single source). Minimum requirements: `shell.rs` unit tests cover truncation/timeout/process-tree kill/non-zero exit/no output/command not found/out-of-range rejection; `provider/sse` and streaming transport tests use fixtures/local servers; context round-trip/repair/read-only, config layering/passthrough/template parsing (including every `templates/providers/*.toml`), provider fixtures, CLI behavior, and local mock e2e tests do not need network; real API integration tests are gated off by default.
