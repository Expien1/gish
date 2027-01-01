# CLI Interface

Requirements in [SPEC.md: CLI Interface](./SPEC.md#5-cli-interface) and [Input Handling](./SPEC.md#7-input-handling); complete tutorial in [guide.md](guide.md).

## Usage

```text
gish [OPTIONS] [MESSAGE...]
gish --init [OPTIONS] [PROMPT...]
gish --obfuscate-key [OPTIONS]
gish --version
```

## Options

| Option | Short | Description |
|---|---|---|
| `--context <path>` | `-c` | JSONL context file; default `gish.jsonl` |
| `--config <path>` | `-f` | Explicit TOML config file; disables automatic `gish.toml`/user config lookup and uses defaults + this file only; missing/invalid exits 2 |
| `--input <value>` | none | One user input: reads the whole file if the value is an existing file path, otherwise literal text |
| `--init` | `-i` | Creates a context template (default `gish.jsonl`; exists -> exit 2) and a `gish.toml` template with empty required `[provider]` fields (`api_key`/`base_url`/`model`) and explicit defaults for the other tables (existing file kept with a stderr warning); stdout empty, exit 0. The system prompt comes from positional args (existing file read in full, otherwise literal text, multiple args joined by spaces) or piped stdin (empty stdin ignored), falling back to the built-in prompt; providing both sources exits 2. Cannot be combined with `--input`/`--json`/`--version`/`--obfuscate-key`/`--show-*`/`--no-tools` (exit 2) |
| `--obfuscate-key` | none | Only obfuscates a plaintext `api_key` in config and writes back to its source file, then exits 0 (no context read, no network; ignores the `[runtime] obfuscate_api_key` switch; already-obfuscated keys are verified and left unchanged); missing `api_key` exits 2. Cannot be combined with `--init`/`--version`/`--input`/`--json`/`--show-*`/`--no-tools`/positional args (exit 2) |
| `--version` | `-v` | Prints `gish <version>` and exits 0 |
| `--json` | `-j` | Sets output format to JSON (equivalent to `[output] format = "json"`); cannot be combined with `--init`/`--version`/`--obfuscate-key` |
| `--show-metadata` | none | JSON only: include aggregate `usage` (prompt/completion/cache); errors with exit 2 under plain text |
| `--show-tools <mode>` | none | Tool output granularity: `off` (default) / `call_only` (commands only) / `all` (commands + model-visible results); overrides `[output] tools` when given |
| `--show-thinking` | none | Include model `reasoning_content` in output (off by default) |
| `--print-request` | none | Print the request gish would send for the current context (endpoint, headers with secrets masked, pretty JSON body) to stdout and exit 0. Read-only: no context repair/write, no shell write-back, no api_key obfuscation write-back, no network request; `api_key` may be unset (prints `Bearer <unset>`). Loads the context with repair disabled, so a context that needs repair errors (exit 1). Cannot be combined with `--init`/`--version`/`--obfuscate-key`/`--json`/`--show-*`/`--input`/positional `MESSAGE` (exit 2); `-c`, `-f`, `--no-tools`, `--color` are allowed |
| `--stream` | `-s` | Stream plain-text output incrementally (sets `stream: true` in requests and prints SSE deltas as they arrive; `--show-thinking` streams reasoning deltas too). Cannot be combined with JSON output (`--json` or `[output] format = "json"`) or with `--init`/`--version`/`--obfuscate-key`/`--print-request`/`--dry-run`/`--show-metadata` (exit 2). Tool calls are buffered until the stream completes; an interrupted stream exits 1 without appending a partial assistant message. |
| `--dry-run` | none | Simulate the first request of a run and print it to stdout (same format as `--print-request`) and exit 0. Unlike `--print-request`, it **accepts input** (`--input`/positional/`MESSAGE`/stdin, same source rules; multiple sources exit 2) and appends it to the previewed `messages` in memory. Fully side-effect free: context repairs from `[repair]` are applied in memory only (warnings printed; never written back), the shell and `api_key` are never persisted/obfuscated, `api_key` may be unset (`Bearer <unset>`), no network request. Missing `base_url` (unless `endpoint` is set) or `model` exits 2 like a real run; no input and no pending user prints the no-pending-input notice and exits 0. Only the first turn is shown. Cannot be combined with `--init`/`--version`/`--obfuscate-key`/`--json`/`--print-request`/`--show-*` (exit 2); `-c`, `-f`, `--no-tools`, `--color`, input sources are allowed |
| `--no-tools` | `-nt` | Disables shell tool calls (plain-text chat): requests omit `tools`/`tool_choice`, no commands run, the loop ends after one turn; overrides `[runtime] enable_tools`; unrelated to `--show-tools` (display only) |
| `--color <mode>` | none | Terminal color: `auto` (default, based on TTY/NO_COLOR/TERM), `always`, `never`; JSON stdout is never colored |
| `--help` | `-h` | Prints usage and exits 0 |
| `MESSAGE...` | — | Positional input, same semantics as `--input`; with `--init` it is the system prompt (text or existing file path) |

Short options exist only for common flags: `-c`, `-f`, `-j`, `-s`, `-i`, `-nt`, `-v`, `-h` (`-nt` is mapped to `--no-tools` before parsing); `--input`, `--obfuscate-key`, the three `--show-*` flags, `--print-request`, `--dry-run` and `--color` have no short form. Help categories: Conversation (`MESSAGE...`, `-c`, `--input`, `-nt`), Setup (`-f`, `-i`, `--obfuscate-key`), Output (`-j`, `-s`, `--show-tools`, `--show-thinking`, `--show-metadata`, `--color`), Preview (`--print-request`, `--dry-run`), Info (`-v`, `-h`). `--help` starts with a Unix-philosophy summary and groups options by user intent (see the help output), with no examples section. Argument-parse errors and usage errors (option conflicts, multiple-input sources, `--show-metadata` without JSON) print the first error line followed by a single dim hint `Try 'gish --help' for usage.` on stderr—run `--help` yourself for the full text. `--init` success notices end with a short `(see \`gish --help\`)` hint. Other errors (missing/invalid config, missing api_key, missing context file) print only the error message.

`--input "hi"` equals `"hi"`; a positional argument that is an existing file path is read as a file. Options may appear before or after MESSAGE; use `--` to end option parsing when a message starts with `-`.

## Input handling

Sources: `--input <value>`, positional `MESSAGE...`, non-terminal stdin (empty stdin is not input)—choose exactly one; providing multiple exits 2. With `--init`, positional args and stdin resolve the system prompt (same rules; `--input` unavailable). Recognized input is wrapped as `{"role":"user","content":"..."}` and appended to the end of the context file (append, not replace).

When none of the three is provided: if the last JSONL line has `role:"user"`, it runs as pending input; otherwise a notice is printed to stderr and gish exits 0 (plain-text stdout empty; JSON output `{"messages":[]}`, with metadata `{"messages":[],"usage":null}`).

## Output and diagnostics

- **stdout** outputs only user-selected content: the model's final answer by default (plain text); with `--show-tools`/`--show-thinking` it follows event order with commands/model-visible results/reasoning; `--json` prints one JSON document (see [json.md](json.md)).
- **stderr** carries all diagnostics: warnings, context repair notices, errors; **even in JSON mode errors go only to stderr**, never polluting stdout.
- Plain text streams in real time (tool calls/results/thinking in event order); JSON prints one object at the end (also when configured `max_turns` is reached, with collected messages/usage).
- Plain text never outputs metadata; `--show-metadata` works only with JSON.
- Colors (`color=auto` and per-stream terminal detection; redirected/piped streams have no color; `--color=always` forces, `--color=never` disables; JSON stdout never colored; argument-parse errors also honor `--color`):
  - stdout by content type: final answer default color; reasoning dim; tool results faint gray (darker than dim, so reasoning and tool output stay distinguishable); tool calls (including raw arguments when parsing fails) cyan.
  - stderr by diagnostic severity (high to low):
    1. **Error** (red): operation cannot continue, non-zero exit (config/usage/parse mismatch/decrypt failure/HTTP non-2xx, etc.).
    2. **Warning** (yellow): recoverable/degraded anomalies and auto-repair notices (context repair, modified system, ignored extra `tool_calls`, write-back failures, etc.); warnings do not always exit 0—reaching `max_turns` warns and exits 3.
    3. **Notice/status** (default): normal results and confirmations (`created ...`, `obfuscated api_key ...`, `already obfuscated; unchanged`, `no pending user input`).
    4. **Hint/detail** (dim): supplementary info attached to errors or warnings (`Try 'gish --help' for usage.`, `last tool result`).
  - Boundaries: fatal conflicts are errors (e.g. `--init` target context exists, exit 2) while tolerated items are warnings (e.g. `--init` config template exists, exit 0); tool execution failure (non-zero exit, invalid arguments, spawn failure) is a dim model-visible tool result (`gish: ...` + `[exit: -1]`), not a gish stderr error.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success: model returned final text, `--init` succeeded, `--version`, or no pending input |
| 1 | Runtime error: I/O, context parsing, provider parse/transport failure |
| 2 | Config/usage error: missing `api_key`, missing/invalid config, context file missing, multiple input sources, action option (`--init`/`--obfuscate-key`) combined with run options, `--init` target exists or multiple prompt sources, `--show-metadata` with plain text, `--json` with action options, etc. |
| 3 | Configured positive `[runtime] max_turns` reached without a plain-text answer (unlimited by default, never triggered) |
| 4 | Provider returned HTTP non-2xx |

## Key error messages

- `gish: api_key not set in config`
- `gish: base_url not set in config` / `gish: model not set in config` (required; `base_url` may be omitted when `endpoint` is set; gish has no vendor defaults; empty strings count as unset)
- `gish: line N: invalid JSON line (...); repair.invalid_lines is false` (exit 1, file untouched)
- `gish: broken tool pairing (...); repair.tool_pairing is false` (exit 1, file untouched)
- `gish: malformed obfuscated api_key ...` (`api_key` starts with `gish-enc:` but the format is invalid; exit 2)
- `gish: api_key cannot be decrypted on this machine (machine_id changed or config edited); replace it with the plaintext key` (exit 2)
- `gish: invalid configuration: <reason>`
- `gish: context file not found: <path>; run \`gish --init\` (or \`gish --init --context <path>\`) first`
- `gish: multiple input sources provided; provide exactly one of --input, positional argument, or stdin`
- `gish: --json cannot be combined with --init, --version, or --obfuscate-key`
- `gish: <option> cannot be combined with --obfuscate-key` (`option` is `--init`/`--version`/`--input`/`--show-*`/`--no-tools`/`MESSAGE`)
- `gish: <option> cannot be combined with --init` (`option` is `--input`/`--version`/`--obfuscate-key`/`--show-tools`/`--show-thinking`/`--show-metadata`/`--no-tools`)
- `gish: <option> cannot be combined with --print-request` (`option` is `--init`/`--version`/`--obfuscate-key`/`--json`/`--show-*`/`--input`/`MESSAGE`/`--dry-run`)
- `gish: <option> cannot be combined with --dry-run` (`option` is `--init`/`--version`/`--obfuscate-key`/`--json`/`--show-*`/`--print-request`)
- `gish: <option> cannot be combined with --stream` (`option` is `--init`/`--version`/`--obfuscate-key`/`--json`/`--show-metadata`/`--print-request`/`--dry-run`)
- `gish: streaming output cannot be combined with JSON output` (from `[output] stream = true` with `-j`/`format = "json"`)
- `gish: multiple system prompt sources provided; provide positional text/file or stdin, not both`
- `gish: --show-metadata requires JSON output (--json or [output] format = "json")`
- `gish: multiple tool_calls returned; only the first is executed`
- `gish: tool_calls returned but tools are disabled; ignoring them`
- `gish: tools are disabled but the context contains tool messages; providers may reject them`
- `gish: MAX_TURNS reached without final answer` (only when a positive `max_turns` is configured and reached; exit 3)
