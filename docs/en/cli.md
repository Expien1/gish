# CLI Interface

Requirements in [SPEC.md: CLI Interface](./SPEC.md#5-cli-interface) and [Input Handling](./SPEC.md#7-input-handling); complete tutorial in [guide.md](guide.md).

## Usage

```text
gish [OPTIONS] [MESSAGE...]
gish --init [OPTIONS] [PROMPT...]
gish --obfuscate-key [OPTIONS]
gish --version
gish --help
```

## Options

| Option | Short | Description |
|---|---|---|
| `--context <path>` | `-c` | JSONL context file; default `gish.jsonl` |
| `--config <path>` | `-f` | Explicit TOML config file; uses built-in defaults + this file only (no default lookup); missing/invalid exits 2 |
| `--input <value>` | none | One user input: reads the whole file if the value is an existing file path, otherwise literal text |
| `--init` | `-i` | Create context + config templates and exit (see [Initialization](#initialization---init)) |
| `--obfuscate-key` | none | Obfuscate a plaintext `api_key` in its config file and exit without reading context or sending requests |
| `--version` | `-v` | Print `gish <version>` and exit 0 |
| `--format <text\|json\|jsonl>` | none | Output format: `text` (default), `json`, or `jsonl`; overrides `[output] format` |
| `--stream` | `-s` | Stream plain-text output incrementally; overrides `[output] stream` (conflicts with `json`/`jsonl` output) |
| `--no-stream` | none | Do not stream; print the result once at the end; overrides `[output] stream = true` |
| `--thinking-output` | none | Include model `reasoning_content` in output; overrides `[output] thinking` |
| `--no-thinking-output` | none | Do not include model `reasoning_content`; overrides `[output] thinking = true` |
| `--metadata-output` | none | JSON only: include aggregate `usage`; overrides `[output] metadata`; exits 2 under plain text and JSONL |
| `--no-metadata-output` | none | Do not include aggregate `usage`; overrides `[output] metadata = true` |
| `--tool-output <mode>` | none | Tool output: `off` (default) / `call_only` / `all`; overrides `[output] tools` |
| `--print-request` | none | Print the request for the current context (endpoint, masked headers, pretty JSON body) and exit 0; read-only, no network |
| `--dry-run` | none | Print the first request of a simulated run (including this run's input) and exit 0; no writes, no network |
| `--tools` | none | Enable shell tool calls; overrides `[runtime] enable_tools = false` |
| `--no-tools` | `-nt` | Disable shell tool calls (plain-text chat): omit `tools`/`tool_choice`, no commands run, loop ends after one turn |
| `--save` | none | Write this run's messages and repairs to the context file (default); overrides `[runtime] save_context = false` |
| `--no-save` | none | Do not write this run's messages or repairs to the context file (in-memory snapshot only); overrides `[runtime] save_context = true` |
| `--color <mode>` | none | Terminal color: `auto` (default, per-stream TTY/`NO_COLOR`/`TERM`), `always`, `never`; JSON stdout never colored |
| `--help` | `-h` | Print the full help and exit 0 |
| `MESSAGE...` | — | Positional input, same semantics as `--input`; with `--init` it is the system prompt (text or existing file path) |

Short options exist only for common flags: `-c`, `-f`, `-s`, `-i`, `-nt`, `-v`, `-h` (`-nt` is mapped to `--no-tools` before parsing); `--format`, `--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output`, `--tools`, `--save`/`--no-save`, `--input`, `--obfuscate-key`, `--print-request`, `--dry-run` and `--color` have no short form. `--help` groups options by user intent: Conversation (`MESSAGE...`, `-c`, `--input`, `--tools`/`--no-tools`, `--save`/`--no-save`), Setup (`-f`, `-i`, `--obfuscate-key`), Output (`--format`, `-s`/`--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output`, `--color`), Preview (`--print-request`, `--dry-run`), Info (`-v`, `-h`). Help is generated from an internal option table in the Unix two-column style: descriptions start at a common column two spaces after the longest spec, wrap to the terminal width from `COLUMNS` (default 80), and keep continuation lines aligned under the description; when the terminal is too narrow for the full column, the description column narrows to half the width and overlong specs move to their own row with an indented description. Paired long-only switches are shown as `--[no-]x`, shorthand for the `--x`/`--no-x` pair (use one, not both); pairs with a short alias keep the explicit `-s, --stream / --no-stream` form.

`--input "hi"` equals `"hi"`; a positional argument that is an existing file path is read as a file. Options may appear before or after MESSAGE; use `--` to end option parsing when a message starts with `-`.

## Conflicts and overrides

**Override semantics:** each output/tool option is tri-state on the command line. If a CLI flag is given, it overrides the config value in **both directions** (`--no-stream` turns off `[output] stream = true`, `--format text` turns off `[output] format = "json"`, `--tools` turns on `[runtime] enable_tools = false`, `--no-save` turns off `[runtime] save_context = true`); if neither side is given, the config value applies. Giving both sides of a pair (`--stream --no-stream`, `--thinking-output --no-thinking-output`, `--metadata-output --no-metadata-output`, `--tools --no-tools`, `--save --no-save`) is a usage error.

Conflicts exit 2, create/modify no files, print the first error line, and add a single dim hint `Try 'gish --help' for usage.` on stderr.

| Option | Cannot be combined with | Allowed with |
|---|---|---|
| `--init` | `--input`, `--format`, `--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output`, `--tools`/`--no-tools`, `--save`/`--no-save`, `--version`, `--obfuscate-key`, `--print-request`, `--dry-run` | `-c`, `-f`, `--color`, positional prompt args, stdin |
| `--obfuscate-key` | `--init`, `--version`, `--input`, `--format`, `--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output`, `--tools`/`--no-tools`, `--save`/`--no-save`, positional args, `--print-request`, `--dry-run` | `-c`, `-f`, `--color` |
| `--version` | `--init`, `--obfuscate-key`, `--format`, `--stream`/`--no-stream`, `--print-request`, `--dry-run` (other run options are ignored) | `--color`, etc. (ignored) |
| `--format <text\|json\|jsonl>` | `--init`, `--version`, `--obfuscate-key`, `--print-request`, `--dry-run`; `--format json`/`jsonl` with effective streaming (`--stream` or `[output] stream = true`) errors at run time (`streaming output cannot be combined with JSON output`) | any other run option (except `--stream` + `json`/`jsonl`) |
| `--stream` / `--no-stream` | each other; `--init`, `--version`, `--obfuscate-key`, `--print-request`, `--dry-run`; effective `json`/`jsonl` format (`--format json`/`jsonl` or `[output] format = "json"`/`"jsonl"` → `streaming output cannot be combined with JSON output`) | `-c`, `-f`, `--color`, `--tools`/`--no-tools`, `--tool-output`, `--thinking-output`/`--no-thinking-output`, input options (note `--metadata-output` needs `json`, so it errors with streaming under text/`jsonl` output) |
| `--thinking-output` / `--no-thinking-output` | each other; `--init`, `--version`, `--obfuscate-key`, `--print-request`, `--dry-run` | all other run options |
| `--metadata-output` / `--no-metadata-output` | each other; `--init`, `--version`, `--obfuscate-key`, `--print-request`, `--dry-run`; `--metadata-output` requires effective `json` output (`--format json` or `[output] format = "json"`), otherwise exits 2 | JSON output settings |
| `--tool-output <mode>` | `--init`, `--version`, `--obfuscate-key`, `--print-request`, `--dry-run` | all other run options |
| `--tools` / `--no-tools` | each other; `--init`, `--obfuscate-key` | `--version` (ignored), previews, all run/output options |
| `--save` / `--no-save` | each other; `--init`, `--obfuscate-key` | `--version` (ignored), previews (no effect—they never write), all run/output options |
| `--print-request` | `--init`, `--version`, `--obfuscate-key`, `--format`, `--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output`, `--input`, positional `MESSAGE`, `--dry-run` | `-c`, `-f`, `--tools`/`--no-tools`, `--color` |
| `--dry-run` | `--init`, `--version`, `--obfuscate-key`, `--format`, `--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output`, `--print-request` | `-c`, `-f`, `--tools`/`--no-tools`, `--color`, `--input`/positional/stdin |

Argument-parse errors (unknown option, invalid value) follow the same pattern: first error line plus the dim hint, honoring `--color` for the error line.

## Input handling

Sources: `--input <value>`, positional `MESSAGE...`, non-terminal stdin (empty stdin is not input)—choose exactly one; providing multiple exits 2. With `--init`, positional args and stdin resolve the system prompt (same rules; `--input` unavailable). Recognized input is wrapped as `{"role":"user","content":"..."}` and appended to the end of the context file (append, not replace) after `api_key` and `base_url`/`model` checks pass; with `--no-save` / `[runtime] save_context = false` it is kept in memory only and the file is not written at all (no repairs either).

When none of the three is provided: if the last JSONL line has `role:"user"`, it runs as pending input; otherwise a notice is printed to stderr and gish exits 0 (plain-text and JSONL stdout empty; JSON output `{"messages":[]}`, with metadata `{"messages":[],"usage":null}`).

## Initialization (`--init`)

`gish --init` creates the context template (default `gish.jsonl`, `-c` changes it; existing -> exit 2) and the config template (default `gish.toml`, `-f` changes it; existing file kept with a warning, exit 0); stdout stays empty. The system prompt comes from positional args (existing file read in full, otherwise literal text, multiple args joined by spaces) or piped stdin (empty stdin ignored), falling back to the built-in prompt; providing both sources exits 2.

Template contents: `[provider]` has only the three required fields, active and empty (`api_key`, `base_url`, `model`); `[runtime]`/`[output]`/`[repair]` explicitly list gish defaults with trailing explanations (including `stream = false`); the detected absolute shell path is filled in. Provider-specific optional fields live in `templates/providers/`. Success notices end with a short `(see \`gish --help\`)` hint; the full help is not printed.

## Preview modes

- **`--print-request`**: prints `POST <url>`, masked headers (`Authorization: Bearer ***` or `Bearer <unset>`), a blank line, and pretty JSON body for the current context, then exits 0. Read-only: loads the context with repair disabled (a context needing repair errors, exit 1), never writes/repairs/persists shell or api_key, sends no request. Missing `base_url` (unless `endpoint` is set) or `model` exits 2; unset `api_key` is allowed. Only the current context is shown (no input, first turn only); previews `stream` from `[output] stream`.
- **`--dry-run`**: same output format, but simulates the first request of a real run: accepts input (`--input`/positional/stdin; multiple sources exit 2) and appends it to the previewed `messages` in memory; applies `[repair]` repairs in memory only (warnings printed, file untouched); never writes/repairs/persists shell or api_key; allows unset `api_key`; ignores `[output]` settings; no input and no pending user prints the no-pending-input notice and exits 0; only the first turn is shown. Previews `stream` from `[output] stream`.

## Output and diagnostics

- **stdout** outputs only user-selected content: the model's final answer by default (plain text); with `--tool-output`/`--thinking-output` it follows event order with commands/model-visible results/reasoning; `--format json` prints one JSON document at the end and `--format jsonl` prints one JSON object per line (see [json.md](json.md)); `--stream` prints plain-text deltas incrementally.
- **stderr** carries all diagnostics: warnings, context repair notices, errors, status notices, hints; **even in JSON/JSONL mode errors go only to stderr**, never polluting stdout.
- Plain text is emitted in event order (tool calls/results/thinking); with `--stream`, content/reasoning arrives as SSE deltas (tool arguments are buffered until the stream ends; interrupted streams exit 1 without appending a partial message). Structured output (`json`/`jsonl`) prints at the end (also when a positive `max_turns` is reached, with collected messages) and is never streamed; errors leave structured stdout empty.
- Plain text and JSONL never output metadata; `--metadata-output` works only with `json`.
- Colors (`color=auto` decides per stream TTY; redirected/piped streams have no color; `--color=always` forces, `--color=never` disables; JSON stdout never colored; argument-parse errors honor `--color`):
  - stdout by content type: final answer default color; reasoning dim; tool results faint gray (darker than dim, so reasoning and tool output stay distinguishable); tool calls (including raw arguments when parsing fails) cyan.
  - stderr by diagnostic severity (high to low):
    1. **Error** (red): operation cannot continue, non-zero exit (config/usage/parse mismatch/decrypt failure/HTTP non-2xx, etc.).
    2. **Warning** (yellow): recoverable/degraded anomalies and auto-repair notices (context repair, modified system, ignored extra `tool_calls`, write-back failures, etc.); warnings do not always exit 0—reaching `max_turns` warns and exits 3.
    3. **Notice/status** (default): normal results and confirmations (`created ...`, `obfuscated api_key ...`, `already obfuscated; unchanged`, `no pending user input`).
    4. **Hint/detail** (dim): supplementary info attached to errors or warnings (`Try 'gish --help' for usage.`, `last tool result`).
  - Boundaries: fatal conflicts are errors (e.g. `--init` target context exists, exit 2) while tolerated items are warnings (e.g. `--init` config template exists, exit 0); tool execution failure (non-zero exit, invalid arguments, spawn failure) is a model-visible tool result (`gish: ...` + `[exit: -1]`, faint gray), not a gish stderr error.
- Full help is printed only for `-h`/`--help`; usage errors print the error line plus the single dim hint; `--init` success notices include `(see \`gish --help\`)` only.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success: model returned final text, `--init`, `--obfuscate-key`, `--version`, `--help`, `--print-request`, `--dry-run`, or no pending input |
| 1 | Runtime error: I/O, context parsing/repair errors when repair disabled, provider parse/transport failure, stream interruption |
| 2 | Config/usage error: missing `api_key`/`base_url`/`model`, missing/invalid config, context file missing, multiple input sources, option conflicts, `--init` target exists or multiple prompt sources, `--metadata-output` without `json` output, structured output+streaming, invalid/undecryptable obfuscated key, `--print-request` on a context needing repair, etc. |
| 3 | Configured positive `[runtime] max_turns` reached without a plain-text answer (unlimited by default, never triggered) |
| 4 | Provider returned HTTP non-2xx |

## Key error messages

- `gish: api_key not set in config`
- `gish: base_url not set in config` / `gish: model not set in config` (required; `base_url` may be omitted when `endpoint` is set; no vendor defaults; empty strings count as unset)
- `gish: streaming output cannot be combined with JSON output`
- `gish: --metadata-output requires JSON output (--format json or [output] format = "json")`
- `gish: <option> cannot be combined with --<option>` (option conflicts and contradictory pairs such as `--stream` vs `--no-stream`)
- `gish: invalid configuration: <reason>`
- `gish: context file not found: <path>; run \`gish --init\` (or \`gish --init --context <path>\`) first`
- `gish: multiple input sources provided; provide exactly one of --input, positional argument, or stdin`
- `gish: multiple system prompt sources provided; provide positional text/file or stdin, not both`
- `gish: malformed obfuscated api_key ...` / `gish: api_key cannot be decrypted on this machine ...` (exit 2)
- `gish: line N: invalid JSON line (...); repair.invalid_lines is false` / `gish: broken tool pairing (...); repair.tool_pairing is false` (exit 1, file untouched)
- `gish: multiple tool_calls returned; only the first is executed`
- `gish: tool_calls returned but tools are disabled; ignoring them`
- `gish: tools are disabled but the context contains tool messages; providers may reject them`
- `gish: MAX_TURNS reached without final answer` (only when a positive `max_turns` is configured and reached; exit 3)
- Usage errors append the dim hint `Try 'gish --help' for usage.`; `--init` notices end with `(see \`gish --help\`)`.
