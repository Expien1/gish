# Testing and Checks

## Commands

```bash
cargo test                                              # unit + CLI + local mock e2e, no API quota
cargo build                                             # expect zero warnings
cargo build --release
GISH_INTEGRATION=1 DEEPSEEK_API_KEY=... cargo test --test integration -- --nocapture   # real API loop (gated)
```

Optional style checks (not enforced by tests): `cargo clippy --all-targets`, `cargo fmt --check`.

## Test layers

Shared integration helpers live in `tests/common/mod.rs` (`MockServer` with JSON/SSE content types and full request-header capture, temp dirs, gish runner, message helpers).

- **Unit tests** (`#[cfg(test)]` inside `src/*.rs`)
  - `config`: TOML-subset value parsing (strings/booleans/numbers/arrays/inline tables and rejected syntax), typed fields, flat passthrough keys and `headers`, gish-owned/reserved key warnings, layering/inheritance (empty strings don't clear, booleans/`max_turns=0` override, headers/body-extras merge and shallow replacement), endpoint override, `gish.toml`/`--config` discovery and `-f` isolation, field defaults/invalid values, `--init` template contents and write-back preserving other content, `api_key` source tracking, parsing of every `templates/providers/*.toml`.
  - `context`: message round-trips (`reasoning_content`/`tool_calls`/unknown `extra` fields), first-line system constraint, malformed-line and tool-pairing repair plus `[repair]` disabled errors without file changes, read-only load (repairs in memory, file untouched), append, system hash.
  - `secret`: round-trip, unrecoverable on another machine, different salt yields different ciphertext, malformed strings rejected.
  - `tools`: shell tool schema shape/`shell_info`, invalid-arguments degradation.
  - `provider/sse`: SSE line variants (`data:`, `[DONE]`, comments/other fields), chunk parsing errors and mid-stream `error` chunks, delta accumulation (text/reasoning, fragmented tool calls by index with call/function extras, usage, unknown-field merge rules, empty content handling, `role` excluded from extras).
  - `provider/openai_compat`: text/tool-call/parallel-call parsing, unknown-field preservation for messages/tool calls/functions, cache fields (DeepSeek + OpenAI nested), request body shape (passthrough merge, gish-owned precedence, `enable_tools`, `stream` flag), `chat_endpoint` (override, trailing slash, query), `prepare` (URL/header order/endpoint), `chat_stream` against a local one-shot server (text/reasoning, fragmented tool calls, JSON fallback, HTTP and mid-stream errors) and `chat` forcing `stream:false`.
  - `output`: header masking rules.
  - `style`: TTY/`NO_COLOR`/`TERM=dumb` decisions, paint wrapping.
  - `shell`: resolution/detection, model description, truncation and full-output file, timeout process-tree kill, non-zero exit, merged stderr, out-of-range `timeout_s` not executed, PowerShell 5.1 UTF-8.
- **`tests/cli.rs`**: network-free CLI behavior—version/help (categories, `-s`), `--init` (system prompt from text/file/stdin, template assertions, option conflicts, hint instead of full help), input sources and multi-source rejection, missing `base_url`/`model`/`api_key`, `--obfuscate-key`, `--dry-run` conflicts, config error handling, `[repair]` disabled errors, output format/color checks, usage-error hint behavior.
- **`tests/mock_e2e.rs`**: local mock Chat Completions/SSE server (0 tokens)—unlimited turns by default and `max_turns`, tool calls and result injection, `reasoning_content` replay, JSON/plain-text output, colors (dim reasoning, faint-gray tool results, cyan commands), config overrides, passthrough fields/headers/warnings, response extra-field round-trip through JSONL, key obfuscation write-back with plaintext auth header, `-nt/--no-tools`, unexpected tool calls with tools disabled and old tool-history warning, context repair, endpoint override and `base_url` query, `--print-request` and `--dry-run` previews (no writes/no network), streaming e2e (text+reasoning with `-s`/config, fragmented tool call then second turn, JSON fallback, missing `[DONE]`, mid-stream error without context append, stream conflicts/preview reflecting stream, `stream_options` warning suppression).
- **`tests/integration.rs`**: runs only when `GISH_INTEGRATION=1`; the test harness writes `DEEPSEEK_API_KEY` into a temporary `gish.toml` (gish itself does not read env vars), then exercises `--init` → input → tool-call loop and checks JSON output and JSONL.

Passing tests does not imply full platform coverage: Linux/macOS code paths are implemented, but this repository's test environment is Windows.
