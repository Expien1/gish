# Architecture and Data Flow

See [SPEC.md](SPEC.md) for authoritative requirements. This document explains module boundaries and the data flow of a run.

## Module responsibilities

```text
src/
  main.rs                  CLI parsing, action modes (--init/--obfuscate-key), input source merging,
                           config/key/repair switch mapping, exit codes
  config.rs                config loading and layered overrides ([provider]/[runtime]/[output]/[repair]),
                           template generation, write-back of shell/api_key
  context.rs               JSONL parsing/appending/init, auto-repair and switches, system hash
  secret.rs                machine-bound api_key obfuscation/decryption (only std/sha2/base64/machine-uid)
  shell.rs                 shell resolution, command execution, timeout process-tree kill, output truncation,
                           model-visible shell description
  provider/
    mod.rs                 Provider trait with ChatRequest/ChatResponse/ProviderError
    openai_compat.rs       OpenAI-compatible request building, response parsing, shell tool schema
  loop.rs                  Agent loop; the only module that calls both provider and shell
  types.rs                 Message, ToolCall, ShellOutput, Usage
  style.rs                 optional ANSI styling
```

Dependency direction (one-way, acyclic):

```text
main -> {config, context, provider, secret, loop, shell, style, types}
loop -> {config, context, provider, shell, style, types}
provider -> types
shell -> types              (no HTTP / JSON / CLI dependency; independently testable)
context -> types
secret -> (third-party crates only)
config -> style             (reuses the ColorChoice enum only)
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
- `shell.rs` depends only on `types.rs`, so timeout, truncation, and process-tree cleanup are independently testable.
- No TOML crate: the hand-written parser supports a small subset (four tables + strings/booleans/non-negative integers), smaller and predictable.
- Appending uses `OpenOptions::append + sync_all` to avoid Windows rename file-lock issues.
- stdout/stderr are read by threads into one channel and merged; the main thread drains with a timeout so background grandchildren holding pipes open cannot hang gish.
- CLI `-nt` is mapped to `--no-tools` before parsing (argh short options support only one character).
