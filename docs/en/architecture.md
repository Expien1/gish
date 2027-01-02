# Architecture and Data Flow

See [SPEC.md](SPEC.md) for requirements. This document covers module boundaries, dependency direction, and the current run flow; design rationale lives in [design-notes.md](design-notes.md).

## Module responsibilities

```text
src/
  main.rs                  Orchestration: action modes (--init/--obfuscate-key/--version/--help),
                           previews (--print-request/--dry-run), normal run flow, config warnings,
                           key/shell resolution, output printing, exit codes
  cli.rs                   Args, help text, conflict rules, UiError
  input.rs                 Input gathering (--input / positional / stdin), BOM stripping
  output.rs                output sink (OutputOptions, JsonCollector, RunOutput, streaming delta methods,
                           emit_stdout), JSON output formatting, preview printing, header masking
  config/
    mod.rs                 Config types, defaults, layered resolve, apply, provider warnings
    parse.rs               Hand-written TOML-subset parser (typed fields, passthrough values, headers)
    template.rs            `gish --init` config template generation/writing (empty required provider fields)
    write.rs               Line-preserving write-back of shell/api_key
    paths.rs               Project/user config discovery
    tests.rs               Config unit tests
  context.rs               JSONL parsing/appending/init, ContextStore (disk or in-memory snapshot), auto-repair (read-only and write-back modes), system hash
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
main: resolve config (--config/default layers), apply --no-tools, resolve color style, print config warnings
      (suppress the stream_options warning when streaming is effective)
  ├─ --version / --help / action and preview conflict checks: exit early on conflicts (error + hint)
  ├─ --init: resolve system prompt (positional/stdin/default) and create context + config template; exit
  ├─ --obfuscate-key: obfuscate plaintext api_key in config and write back to its source file; exit
  ├─ check context file exists
  ├─ --print-request: require base_url/endpoint + model; load context with repair disabled;
  │                   build PreparedRequest via shared prepare_preview (placeholder key); print; exit
  ├─ --dry-run: gather input; require base_url/endpoint + model; load context read-only with [repair]
  │             (in-memory repairs + warnings); append input/pending user in memory; prepare/print; exit
  ▼
normal run: compute effective format/stream/thinking/metadata/tools (CLI tri-state overrides config), reject JSON+stream, validate --metadata-output requires JSON
  ├─ gather_input (one of: --input / positional args / piped stdin)
  ├─ input present: require api_key (decrypt or obfuscate+write back per switch) → require base_url/model
  │                  → resolve shell and write back absolute path → append user line
  └─ no input: context::load (apply [repair] or error) → if last line is user continue, otherwise notice and exit 0
  ▼
loop::run
  ├─ initial load: record hash of first system message; warn if tools disabled but tool history exists
  ├─ each turn: reload JSONL from disk (applying [repair]) -> build ChatRequest (stream flag from output)
  │    ├─ non-stream: provider.chat(request)
  │    └─ stream: provider.chat_stream(request, |delta| forward Content/Reasoning deltas to RunOutput)
  │                then output.finish_response() (close styles, trailing newline)
  │    ├─ append assistant line (Model-generated message including unknown extra fields)
  │    ├─ tools disabled: warn/ignore unexpected tool_calls, finish with text reply
  │    ├─ no tool_calls: finish with text reply
  │    └─ tool_calls: take the first -> shell::run -> append tool line -> next turn
  └─ at the end, reload first line and compare hash; warn on stderr on mismatch
  ▼
main: stdout outputs only user-selected content (JSON object, JSONL lines, or final text unless already streamed);
      stderr outputs all diagnostics; map outcome to exit code (see [cli.md](cli.md#exit-codes))
```

## Structural conventions

- Reload JSONL every turn (from disk, or from an in-memory snapshot when `[runtime] save_context = false`; no cross-run cache); repair rules in [context.md](context.md#context-auto-repair-delete-first).
- `shell.rs` depends only on the standard library; timeout/truncation/process-tree logic is independently testable.
- `tools.rs` owns the hard-coded `shell` tool schema/argument parsing; `provider/` only handles transport.
- Request assembly is pure and single-sourced: `build_request_body` (passthrough → gish-owned) and `OpenAiCompat::prepare` (endpoint + ordered headers + body) are shared by the real send path and both preview modes, so previews cannot drift from what is sent.
- `RunOutput` in `output.rs` owns all stdout/JSON collection and streaming delta state; `loop.rs` only emits events (`reasoning`, `content`, `tool_call`, `tool_result`, `usage`, `message`), so output modes do not branch inside the loop.
- Config warnings are pure functions over the merged config (`filter_managed_headers`, `provider_warnings`), collected once in `LoadedConfig::warnings` and printed by `main`.
- Unknown provider fields at every message nesting level (`Message`, `ToolCall`, `FunctionCall`) are preserved via `#[serde(flatten)] extra` and replayed verbatim.
- Preview paths share `prepare_preview` and never call key/shell write-back or context append; `--dry-run` uses the read-only context loader.
