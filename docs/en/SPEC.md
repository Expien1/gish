# gish Implementation Requirements

**Language**: Rust (edition 2024+)  
**Primary provider**: DeepSeek (OpenAI Chat Completions-compatible format)  
**Only persistent state**: the context JSONL file (default `gish.jsonl`, set with `-c/--context`)

This document defines requirements and design constraints; topic documents are the single source of truth for contracts—details are not repeated here:

| Topic | Single source of truth |
|---|---|
| CLI options, input, conflicts, colors, exit codes, errors | [cli.md](cli.md) |
| Config lookup/fields/template/model names/api_key obfuscation | [config.md](config.md) |
| Context JSONL format, repair rules, system hash mechanism | [context.md](context.md) |
| Shell tool contract, timeout, truncation, shell resolution | [shell.md](shell.md) |
| JSON output schema and filter rules | [json.md](json.md) |
| Module responsibilities, dependency direction, data flow | [architecture.md](architecture.md) |
| Test layers and check commands | [testing.md](testing.md) |
| Design references and tradeoff rationale | [design-notes.md](design-notes.md) |

## 1. Project Overview

gish is a single-command terminal agent harness: the persistent state is one editable plain-text JSONL file; users (or external tools) supply input, the model observes or changes the environment through the single `shell` tool, and gish appends assistant messages and tool results back to the same JSONL, with final output on stdout. Users retain full edit rights over the JSONL.

**Success criteria**: single binary, zero runtime dependencies; low friction from typing a command to the model's first response; pipe-friendly stdout; shell loop works on Linux/macOS/Windows (PowerShell 5.1 and 7+); dependencies restricted to the allow list.

**Non-goals (explicitly not doing)**: multi-provider abstraction; streaming output; parallel tool calls; built-in extension mechanism; sandbox/approval flow; session recovery; TUI; automatic context compaction; automatic AGENTS.md/SYSTEM.md loading; cost/budget control.

## 2. Architecture and Data Flow

High-level flow:

```text
Context JSONL (only persistent state)
  → input handling / --init / --obfuscate-key action branches
  → load messages and apply [repair]
  → Agent loop (coordinates provider and shell; reloads JSONL from disk every turn)
  → stdout prints user-selected content; stderr prints all diagnostics
```

Module boundaries, dependency direction, and detailed flow live in [architecture.md](architecture.md) (single source). Hard constraints: `shell.rs` has no HTTP/JSON/CLI dependency and is independently testable; `loop.rs` is the only module calling both provider and shell.

## 3. Dependency Constraints

### 3.1 Allowed Runtime Dependencies

| crate | Version | Feature | Purpose |
|---|---|---|---|
| `ureq` | 3.x | `default-features = false`, `features = ["rustls", "json"]` | HTTP; **do not use `rustls-no-provider`** (missing root certs panics); `rustls` currently pulls in `aws-lc-rs` |
| `serde` | 1.x | `features = ["derive"]` | Serialization |
| `serde_json` | 1.x | `default-features = false`, `features = ["alloc"]` | JSON |
| `argh` | 0.1.x | default | CLI parsing |
| `anyhow` | 1.x | default | Error handling |
| `machine-uid` | 0.6.x | default | Read local `machine_id` (api_key obfuscation) |
| `sha2` | 0.11.x | `default-features = false`, `features = ["alloc"]` | SHA-256 |
| `base64` | 0.23.x | `default-features = false`, `features = ["alloc"]` | Base64URL |

**Forbidden**: `tokio`, `reqwest`, `hyper`, `clap`, `duct`, any agent framework, any shell-detection crate, vector databases, session storage libraries.

### 3.2 Required `Cargo.toml` Configuration

```toml
[profile.release]
lto = true
strip = true
codegen-units = 1
```

## 4. Context JSONL Specification

JSONL is gish's only persistent state: line 1 must be `role: "system"`, followed by `user`/`assistant`/`tool`; assistant `tool_calls` and `reasoning_content` must be preserved and replayed completely; `[repair]` controls load-time auto-repair (by default deletes definitely unusable content and writes back atomically; when disabled, errors with exit 1 and leaves the file unchanged). See [context.md](context.md) for full format, fields, repair rules, and system hash.

### 4.3 `reasoning_content` Replay Requirement

**Fact (not a design choice)**: in DeepSeek thinking mode, requests carrying `tools` must replay the complete `reasoning_content` of every historical assistant message (even if that turn made no tool call); otherwise HTTP 400 may occur.

Requirements: the message struct includes `reasoning_content: Option<String>` (`skip_serializing_if = "Option::is_none"`); after JSONL deserialization it is placed verbatim into the next request; returning `reasoning_content` from the model without saving it is an implementation bug.

The tool schema is generated in code and never stored in JSONL, so editing context cannot widen the model's capability boundary.

### 4.5 Initialization

`gish --init` creates the context (never overwriting an existing file) and a `gish.toml` template (existing file kept with a warning); system prompt sources and conflict rules are in [cli.md](cli.md); template fields/defaults are in [config.md](config.md); the default prompt is tool-agnostic and minimal (tool capability comes from the request's `tools` schema), and users may freely edit line 1.

## 5. CLI Interface

CLI options, short forms, input sources, conflicts between action options (`--init`/`--obfuscate-key`) and run options, `--help` structure, output and color semantics, exit codes, and error messages are all defined in [cli.md](cli.md) as the single source.

Requirement constraints: a run accepts only one input source; `stdout` outputs only user-selected content; all diagnostics go only to `stderr`; exit codes: 0=success, 1=runtime error, 2=config/usage error, 3=`max_turns` reached, 4=provider HTTP non-2xx.

## 6. Configuration

Config sources/layers, four-table (`[provider]`/`[runtime]`/`[output]`/`[repair]`) fields, template/defaults, shell path write-back, model names and `reasoning_effort` mapping, and `api_key` obfuscation format/algorithm/threat model are all defined in [config.md](config.md) as the single source.

Requirement constraints:

- `--config <path>` uses built-in defaults + that file only; otherwise layers are built-in defaults → user config → nearest project `gish.toml`; unknown fields/invalid values exit 2.
- API key is read only from config (no env vars, no `--api-key`, never written to JSONL/stdout/logs); plaintext keys are obfuscated and written back to the supplying config file per `[runtime] obfuscate_api_key`; missing key exits 2 without sending a request (no pending input does not require a key).
- `max_turns` defaults to 0 (unlimited); `enable_tools = false` omits `tools`/`tool_choice` and degrades to plain-text chat.
- `[repair] invalid_lines` / `tool_pairing` both default to `true`; when disabled, loading errors with exit 1 and leaves the file untouched.

## 7. Input Handling

Input sources (`--input`, positional args, piped stdin—exactly one; existing file path read in full, else literal text), append-user semantics, no-input behavior, and error messages are in [cli.md](cli.md). `--init` resolves its system prompt with the same rules (`--input` cannot be combined with `--init`).

## 8. Shell Tool Contract

The single `shell` tool schema (hard-coded), parameters and timeout semantics, merged output and middle truncation, timeout process-tree kill, shell resolution, and the PowerShell 5.1 UTF-8 layer are in [shell.md](shell.md).

Requirement constraints: out-of-range `timeout_s` is rejected without running the command; timeouts leave no orphan processes; non-zero exit codes are normal results (model-visible), and only argument validation or spawn failure yields an error tool result; the tool description includes stable `Current shell: <absolute path> (<type>).`.

## 9. Provider: OpenAI-Compatible Format

### 9.1 Request Construction

`POST {base_url}/chat/completions`; the body contains `model`, `messages`, `stream: false`, `tool_choice: "auto"`, `tools: [shell schema]` (omitted along with `tool_choice` when `enable_tools=false`), plus optional `reasoning_effort` and `max_tokens` (sent only when configured).

**Do not send** `temperature`, `presence_penalty`, `frequency_penalty` (no effect in DeepSeek thinking mode), nor `thinking` (not an OpenAI Chat Completions field). `tool_calls[0].function.arguments` is a JSON string and must be parsed.

### 9.2 Response Parsing

- `choices[0].message`'s `content` / `reasoning_content` / `tool_calls` are saved as-is (missing fields omitted); when `tool_calls` is non-empty only the first is taken, others are ignored with a stderr warning.
- Invalid `function.arguments` or missing `command`: inject tool result `gish: invalid tool arguments\n[exit: -1]` and continue the loop without aborting.
- `usage` supports both DeepSeek top-level `prompt_cache_hit_tokens`/`prompt_cache_miss_tokens` and OpenAI nested `prompt_tokens_details.cached_tokens` (mapped to hit/miss).
- Non-2xx returns `ProviderError::Http` (exit 4); invalid response returns `ProviderError::Parse` (exit 1); transport errors exit 1. Response diagnostics clip to the first 500 characters.

## 10. Agent Loop

Loop implementation and data flow are in [architecture.md](architecture.md); required behavior:

- **Reload JSONL from disk every turn** as `messages`, ensuring the `reasoning_content`/`tool_calls` round-trip runs for real each turn and stays in sync with manual edits.
- Appending uses `OpenOptions::append + sync_all` (avoids Windows rename locking); assistant/tool lines follow [context.md](context.md) format.
- Plain-text replies append an assistant line and finish; non-empty tool_calls executes only the first, appends assistant(tool_calls) + tool line, and continues.
- Tools disabled (`enable_tools=false` or `-nt`): requests omit tools and the loop ends after one turn; if the server still returns `tool_calls`, warn on stderr and ignore; if context contains old tool messages, warn at startup (file untouched).
- Reaching a positive `max_turns` limit stops requesting; existing context is kept, stderr prints a last-tool-result summary and warning, exit 3 (JSON mode outputs collected messages/usage).
- At run end, reload line 1 and compare its hash; changes only warn (see [11](#11-system-integrity-check)).

## 11. System Integrity Check

At run start, record the FNV-1a 64-bit hash of the canonical JSON of line 1; reload and compare at run end. On mismatch, stderr prints `gish: system message was modified during this run; review the context file`; nothing is restored or blocked. Mechanism in [context.md](context.md).

Rationale: the Persona Persistence Attacks paper treats "a model modifying its own persistent identity file" as a cross-session attack surface; gish's single-file architecture is a minimal version, and the hash check only provides **visibility**, not a sandbox.

## 12. Error Handling

Error categories, exit codes, and error messages are single-sourced in [cli.md](cli.md), [context.md](context.md), [config.md](config.md), and [shell.md](shell.md). Principles:

- Cannot continue → error (stderr red, non-zero exit); can continue/degrade/auto-repair → warning (yellow, usually exit 0, `max_turns` is the exit-3 exception); normal results/status use the default color; hints, reasoning, and stdout tool results use dim.
- Context repair follows `[repair]` switches or errors; missing `api_key` sends no request; tool execution failures are model-visible tool results, not stderr diagnostics.

## 13. Test Requirements

Test layers, coverage, and commands are in [testing.md](testing.md) (single source). Minimum requirements: `shell.rs` unit tests cover truncation/timeout/non-zero exit/no output/command not found/out-of-range rejection; context round-trip, repair switches, config layering, provider fixtures, CLI, and local mock e2e tests do not need network; real API integration tests are gated off by default.
