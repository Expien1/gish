# Architecture and Data Flow

See [SPEC.md](SPEC.md) for authoritative requirements. This document explains module boundaries and the data flow of a run.

## Module responsibilities

```text
src/
  main.rs                  Orchestration: action modes (--init/--obfuscate-key), run flow, config warnings,
                           --print-request handling, key/shell resolution, exit codes
  cli.rs                   Args, help text, conflict rules, UiError
  input.rs                 Input gathering (--input / positional / stdin), BOM stripping
  output.rs                output sink (OutputOptions, JsonCollector, RunOutput, emit_stdout),
                           JSON output formatting, --print-request preview, header masking
  config/
    mod.rs                 Config types, defaults, layered resolve, apply, provider warnings
    parse.rs               Hand-written TOML-subset parser (typed fields, passthrough values, headers)
    template.rs            `gish --init` config template generation/writing (empty required provider fields)
    write.rs               Line-preserving write-back of shell/api_key
    paths.rs               Project/user config discovery
    tests.rs               Config unit tests
  context.rs               JSONL parsing/appending/init, auto-repair and switches, system hash
  secret.rs                machine-bound api_key obfuscation/decryption (only std/sha2/base64/machine-uid)
  shell.rs                 shell resolution, command execution, timeout process-tree kill, output truncation,
                           model-visible shell description, ShellOutput
  tools.rs                 Hard-coded `shell` tool schema and argument parsing
  provider/
    mod.rs                 Provider trait (chat + chat_stream) with ChatRequest/ChatResponse/ProviderError
    openai_compat.rs       Request assembly (passthrough + typed + gish-owned), PreparedRequest,
                           response parsing with unknown-field preservation, HTTP transport,
                           blocking SSE reading with JSON fallback
    sse.rs                 Pure SSE line/chunk parsing, delta merging and SseAccumulator
  loop.rs                  Agent loop; emits events to RunOutput; only module calling provider + shell
  types.rs                 Message (with passthrough `extra`), ToolCall, FunctionCall, Usage
  style.rs                 optional ANSI styling
```

Dependency direction (one-way, acyclic):

```text
main -> {cli, input, output, config, context, provider, secret, loop, shell, style, tools, types}
loop -> {config, context, output, provider, shell, style, tools, types}
provider -> {tools, types}
input -> {cli, context}
output -> {config, provider, style, types}
cli -> {config, style}
shell -> (std only)         (no HTTP / JSON / CLI / types dependency; independently testable)
context -> types
secret -> (third-party crates only)
style -> config             (reuses the ColorChoice enum only)
```

## Data flow of one run

```text
main: resolve config (--config/default layers) and merge CLI output/tool overrides; check context file exists
  ├─ --init: resolve system prompt (positional/stdin/default) and create context + config template; exit
  ├─ --obfuscate-key: obfuscate plaintext api_key in config and write back to its source file; exit
  ├─ --version / --help: exit immediately
  ▼
gather_input (one of: --input / positional args / piped stdin)
  ├─ input present: resolve api_key (decrypt or obfuscate+write back per switch) → resolve shell and write back
  │                  absolute path → append user line
  └─ no input: context::load (apply [repair] or error) → if last line is user continue, otherwise notice and exit 0
  ▼
loop::run
  ├─ initial load: record hash of first system message; warn if tools disabled but tool history exists
  ├─ each turn: reload JSONL from disk (applying [repair]) -> provider.chat -> append assistant line
  │    ├─ tools disabled: warn/ignore unexpected tool_calls, finish with text reply
  │    ├─ no tool_calls: append assistant text line and finish
  │    └─ tool_calls: take the first -> shell::run -> append tool line -> next turn
  └─ at the end, reload first line and compare hash; warn on stderr on mismatch
  ▼
main: stdout outputs only user-selected content; stderr outputs all diagnostics; map outcome to exit code
      (see [cli.md](cli.md#exit-codes))
```

## Key design decisions

- Reload JSONL from disk every turn: exercises the `reasoning_content`/`tool_calls` round-trip for real on every turn and stays in sync with manual edits; repair rules in [context.md](context.md#context-auto-repair-delete-first).
- `shell.rs` depends only on the standard library, so timeout, truncation, and process-tree cleanup are independently testable.
- No TOML crate: the hand-written parser supports a small subset (four tables + one-line strings/booleans/numbers/arrays/inline tables), smaller and predictable.
- The agent loop reports events to `RunOutput` (plain-text printing + JSON collection live in `output.rs`); streaming forwards `Delta::Content`/`Delta::Reasoning` to the same sink, tool calls are still accumulated and handled after the stream ends.
- Request assembly is pure and single-sourced: `build_request_body` (extras -> typed -> gish-owned) and `OpenAiCompat::prepare` (endpoint + ordered headers + body) are shared by the real send path and `--print-request`, so the preview cannot drift from what is sent.
- Config validation/warnings are pure functions over the merged config (`filter_managed_headers`, `provider_warnings`), collected once in `LoadedConfig::warnings` and printed by `main`.
- Appending uses `OpenOptions::append + sync_all` to avoid Windows rename file-lock issues.
- stdout/stderr are read by threads into one channel and merged; the main thread drains with a timeout so background grandchildren holding pipes open cannot hang gish.
- CLI `-nt` is mapped to `--no-tools` before parsing (argh short options support only one character).
