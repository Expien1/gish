# Testing and Checks

## Commands

```bash
cargo test                                              # unit + CLI + local mock e2e, no API quota
cargo clippy --all-targets -- -D warnings
cargo fmt --check
cargo build --release
GISH_INTEGRATION=1 DEEPSEEK_API_KEY=... cargo test --test integration -- --nocapture   # real API loop (gated)
```

## Test layers

- **Unit tests** (`#[cfg(test)]` inside `src/*.rs`)
  - `shell`: resolution/detection, model description, truncation and full-output file, timeout process-tree kill, non-zero exit, merged stderr, out-of-range `timeout_s` not executed, PowerShell 5.1 UTF-8.
  - `context`: message round-trips (`reasoning_content`/`tool_calls`), first-line system constraint, malformed line and tool-pairing repair plus `[repair]` disabled errors without file changes, append, system hash.
  - `secret`: round-trip, unrecoverable on another machine, different salt yields different ciphertext, malformed strings rejected.
  - `provider/openai_compat`: text/tool-call/parallel-call parsing, invalid arguments fallback, DeepSeek and OpenAI cache fields, request body shape (`enable_tools` with/without tools, no `temperature`/`thinking`).
  - `config`: four-table parsing, layer overrides, project config walk-up, `gish.toml`/`--config`, field defaults and invalid values, template and write-back preserving other content, `api_key` source tracking.
  - `style`: color mode parsing, TTY/`NO_COLOR`/`TERM=dumb` decisions.
- **`tests/cli.rs`**: network-free CLI behavior—version/help, init (system prompt from text/file/stdin) and option conflicts, input sources, multi-source rejection, config errors, missing key, `-nt`, `--obfuscate-key`, `[repair]` disabled errors without file changes, output format/color checks.
- **`tests/mock_e2e.rs`**: local mock Chat Completions server (0 tokens)—unlimited turns by default and `max_turns`, tool calls and result injection, `reasoning_content` replay, JSON/plain-text output, colors, config overrides, key obfuscation write-back with plaintext auth header, `-nt/--no-tools`, unexpected tool calls with tools disabled and old tool-history warning, context repair.
- **`tests/integration.rs`**: runs only when `GISH_INTEGRATION=1`; the test harness writes `DEEPSEEK_API_KEY` into a temporary `gish.toml` (gish itself does not read env vars), then exercises `--init` → input → tool-call loop and checks JSON output and JSONL.

Passing tests does not imply full platform coverage: Linux/macOS code paths are implemented, but this repository's test environment is Windows.
