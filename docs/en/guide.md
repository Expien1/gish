# gish User Guide

A complete tutorial for users: covers every command and option, input modes, initialization, configuration, context files, the shell tool, output modes, and exit codes. For exact contracts see [cli.md](cli.md), [config.md](config.md), [context.md](context.md), [shell.md](shell.md), [json.md](json.md).

## 1. Mental model

gish is a one-shot command, not a long-running chat program:

```text
gish.jsonl ──► read the whole file as conversation history
               ├─ append this run's user message (optional)
               ├─ call the model; the model may call the only tool: shell
               ├─ append assistant and tool messages back to gish.jsonl
               └─ print the requested output and exit
```

- The only persistent state is the context JSONL file (default `gish.jsonl`, `-c/--context` changes it); one context file equals one session/agent, editable anytime, deletable, backup-able, with no hidden state.
- The model has only the `shell` tool; its definition is hard-coded in the binary, so editing JSONL cannot change the model's capability boundary.
- stdout prints only user-selected content; stderr prints all diagnostics.

## 2. Installation

- crates.io: `cargo install gish-agent` (package `gish-agent`, binary `gish`).
- GitHub Releases: download the archive for your platform, extract, and put `gish` (`gish.exe` on Windows) on `PATH`.
- Source: `cargo build --release` produces `target/release/gish` (`gish.exe` on Windows).
- Check: `gish --version` or `gish -v` prints `gish <version>`.

## 3. CLI overview

```text
gish [OPTIONS] [MESSAGE...]
gish --init [OPTIONS] [PROMPT...]
gish --obfuscate-key [OPTIONS]
gish --version
gish --help
```

### 3.1 Options

| Option | Short | Purpose |
|---|---|---|
| `--context <path>` | `-c` | Context JSONL path (default `gish.jsonl`) |
| `--config <path>` | `-f` | Explicit TOML config file; uses built-in defaults + this file only, no default lookup |
| `--input <value>` | none | One input: existing file path read in full, otherwise literal text |
| `--init` | `-i` | Create context and config templates and exit; positional args or stdin can supply the system prompt |
| `--obfuscate-key` | none | Only obfuscate a plaintext `api_key` in config and write back to its source file, then exit |
| `--version` | `-v` | Print version and exit |
| `--json` | `-j` | Set output format to JSON (equals `[output] format = "json"`) |
| `--show-tools <mode>` | none | `off` (default) / `call_only` / `all`; overrides `[output] tools` |
| `--show-thinking` | none | Include model `reasoning_content` in output |
| `--show-metadata` | none | JSON only: include aggregate `usage`; errors with exit 2 under plain text |
| `--no-tools` | `-nt` | Disable the shell tool, degrading to plain-text chat; overrides `[runtime] enable_tools` |
| `--color <mode>` | none | `auto` (default) / `always` / `never` |
| `--help` | `-h` | Print help and exit |
| `MESSAGE...` | — | Positional input, same as `--input`; with `--init`, system prompt text or file |

Options may appear before or after the message; use `--` to end option parsing when the message starts with `-`.

### 3.2 Action options and conflicts

These are mutually exclusive action modes; conflicts exit 2 without creating/modifying files:

- **`--json`** cannot be combined with `--init`, `--version`, `--obfuscate-key`.
- **`--init`** cannot be combined with `--input`, `--json`, `--version`, `--obfuscate-key`, `--show-tools`, `--show-thinking`, `--show-metadata`, `--no-tools`; `-c`, `-f`, `--color`, positional args, and stdin are allowed.
- **`--obfuscate-key`** cannot be combined with `--init`, `--version`, `--input`, `--json`, `--show-*`, `--no-tools`, positional args; `-f`, `-c`, `--color` are allowed.
- **`--version`** conflicts with `--init`/`--obfuscate-key`/`--json` (other runtime options are ignored since version prints and exits).

Error messages use `gish: <option> cannot be combined with --<action>` or `--json cannot be combined with --init, --version, or --obfuscate-key`.

## 4. Initialization: `--init`

`gish --init` creates the context file (default `gish.jsonl`, `-c` changes it) and a config template (default `gish.toml`, `-f` changes it); stdout is empty, stderr prints creation results and next steps:

- Context exists: exit 2, no overwrite.
- Config template exists: keep the original file, print a yellow warning, exit 0, and still print next-step hints.
- System prompt source (same rules as regular input, choose one):
  1. Positional args: `gish --init prompt.txt` reads an existing file in full (leading UTF-8 BOM stripped); `gish --init "You are ..."` joins multiple args with spaces as literal text; a nonexistent path is treated as literal text.
  2. Piped stdin: `echo "You are ..." | gish --init` (empty stdin does not count).
  3. Neither provided: use the built-in tool-agnostic minimal default prompt.
- Both positional args and stdin: exit 2, no files created.
- The generated context contains only one system message, freely editable; the config template explicitly lists all defaults for `[runtime]`/`[output]`/`[repair]`, has only the required empty `[provider]` fields (`api_key`, `base_url`, `model`), and fills in the auto-detected absolute shell path. Provider-specific optional fields: see `templates/providers/`.

## 5. Input modes (running tasks)

### 5.1 Three sources (choose one)

1. **Positional args `MESSAGE...`**: multiple args are joined with spaces; if the result is an existing file path, read the file in full, otherwise literal text.
2. **`--input <value>`**: same rules as positional args, no short form. `gish --input "hi"` equals `gish "hi"`.
3. **Piped/redirected stdin**: when stdin is not a terminal, read everything; empty stdin does not count.

Providing multiple sources (e.g. positional + stdin, `--input` + positional) exits 2; no merging or guessing.

### 5.2 Append semantics and pending input

- Recognized input is wrapped as `{"role":"user","content":"..."}` and **appended** (not replaced) to the context file, then gish runs.
- With none of the three sources: if the last JSONL line is `role: "user"`, run it as pending input; otherwise print `gish: no pending user input...` on stderr and exit 0 (plain-text stdout empty; JSON outputs `{"messages":[]}`, with metadata `{"messages":[],"usage":null}`). This path does not require `api_key`.
- To send literal text identical to an existing filename in the cwd, use piped stdin or append a JSONL line manually.

## 6. Configuration and API Key

Complete fields, template, and rules in [config.md](config.md).

### 6.1 Lookup and layering

- With `-f/--config <path>`: built-in defaults + that file; the file must exist and be valid, and no default config is read.
- Without `-f`, overlay low to high: built-in defaults → user `$XDG_CONFIG_HOME/gish/config.toml` (else `~/.config/gish/config.toml`; Windows falls back to `%USERPROFILE%\.config\gish\config.toml`) → project `gish.toml` (walk up from cwd to a directory containing `.git` or the filesystem root). Fields override layer by layer; missing files are ignored silently.
- Unknown config keys in `[runtime]`/`[output]`/`[repair]`, unknown sections, or invalid values exit 2; unknown `[provider]` keys are passthrough. Legacy `.gish.toml` is no longer recognized.

### 6.2 Four config tables

```toml
[provider]
api_key = "sk-..."          # required; missing/empty -> exit 2; may be stored as gish-enc:...
base_url = "https://api.deepseek.com"   # required unless endpoint is set; API base URL
model = "deepseek-flash"    # required; model name (no built-in vendor defaults)
# endpoint = "https://host/v1/chat/completions"   # optional full URL override (wins over base_url)
# Optional provider fields (reasoning_effort, max_tokens, thinking, enable_thinking,
# temperature, headers, ...) are passthrough keys; see templates/providers/<vendor>.toml.

[runtime]
shell = "C:\\...\\powershell.exe"  # optional: path or PATH name; auto-detected and written back if unset
max_turns = 0               # 0/omitted = unlimited; positive = max requests per run
obfuscate_api_key = true    # obfuscate plaintext api_key and write back automatically
enable_tools = true         # false = omit tools, run no tools (plain-text chat)

[output]
format = "text"             # text | json
metadata = false            # JSON only: aggregate usage
tools = "off"               # off | call_only | all
thinking = false            # output reasoning_content
stream = false              # stream plain-text output (not with JSON output)
color = "auto"              # auto | always | never

[repair]
invalid_lines = true        # delete malformed JSON lines after line 1 and write back
tool_pairing = true         # drop unpaired tool / tool_calls messages and write back
```

- `shell`: absolute/relative path or PATH name; supports bash/zsh/sh/dash/ksh/fish/ash (`-c`), pwsh, powershell (5.1 UTF-8 layer), cmd; unknown/missing exits 2. When a config file source exists, the resolved absolute path is written back to `[runtime] shell` of the effective config file (other lines/comments preserved, only that line changes) and future runs skip detection; the tool description shows `Current shell: <path> (<type>).`.
- `max_turns`: reaching a positive limit stops requesting and exits 3 (see section 9).
- `enable_tools = false` equals `-nt/--no-tools` (overrides to false for this run only).
- `[output]` fields merge with CLI: `-j` forces json; explicit `--show-tools` overrides config; `--show-thinking`/`--show-metadata` OR with config booleans.
- Model names: no defaults; set `model` from the vendor docs. `reasoning_effort` is a passthrough field sent verbatim when present and omitted when absent (vendors map values themselves, e.g. DeepSeek `minimal→low`, `medium→high`, `ultra→max`). Vendor fragments with official docs links live in `templates/providers/`.
- Constants not in config: `DEFAULT_TIMEOUT_S=600`, `MAX_TIMEOUT_S=3600`, `OUTPUT_MAX_CHARS=100_000`, provider global HTTP timeout 600s, tool schema. Common optional request fields (`temperature`, `top_p`, `reasoning_effort`, `max_tokens`, `thinking`, ...) are passthrough keys; gish sends only what is configured.

### 6.3 API Key and obfuscation

- `api_key` is read only from config: no env vars (`DEEPSEEK_API_KEY` ignored), no `--api-key`, never written to stdout/JSONL/logs; missing exits 2 without sending requests.
- Plaintext key with `[runtime] obfuscate_api_key = true`: before the request, obfuscate and write back to the **config file that supplied the key** (only the `api_key` line is replaced, inline comment preserved, other lines unchanged); this run still uses plaintext. Prefix format `gish-enc:<salt>:<base64url>`: `salt` is a Unix nanosecond timestamp, `seed = SHA256(machine_id || salt)`, keystream blocks `SHA256(seed || counter_be_u64)` truncated to plaintext length and XORed; `machine_id` comes from `machine-uid`.
- Values prefixed with `gish-enc:` are always decrypted before use (even with the switch false, never converted back to plaintext); malformed prefix or decrypt failure exits 2.
- An obfuscated key decrypts only on the machine that created it; after moving machines/reinstalling, re-enter plaintext (`obfuscate_api_key = false` only disables write-back and cannot decrypt existing ciphertext). If decryption produces valid UTF-8 garbage, it may surface as API HTTP 401 (exit 4). This prevents shoulder-surfing/accidental commits; **it is not encryption**.
- Unreadable `machine_id` at runtime: skip write-back with a yellow warning, run with plaintext; explicit `--obfuscate-key` exits 2.
- Manual action: `gish --obfuscate-key` reads resolved config; plaintext key is obfuscated and written back with exit 0 (ignores `obfuscate_api_key=false`); already-obfuscated keys are validated locally and kept, exit 0; missing key or decrypt failure exits 2; write failure exits 1.
- Write-back failure (read-only file, etc.) only warns on stderr and continues this run (except explicit `--obfuscate-key`, which exits 1).

## 7. Context JSONL specification and editing

See [context.md](context.md) for full format and repair rules.

### 7.1 File structure

- Line 1 must be a JSON object with `role: "system"`; `--init` writes a tool-agnostic minimal default prompt that users may replace/edit freely.
- Lines 2..N are chronological `user` / `assistant` / `tool` messages; gish sends them verbatim as the request `messages` array.
- `role: "system"` after line 1 is ignored with a stderr warning (line kept); blank lines ignored.
- Fields: `user` needs `content`; plain assistant has `content` plus optional `reasoning_content`; assistant tool calls have `content: null` + `tool_calls` (each with `id`, `type: "function"`, `function.name`, `function.arguments` string) + optional `reasoning_content`; `tool` needs `tool_call_id` and `content` (merged shell output + status line).
- `reasoning_content` returned by the model must be saved and replayed verbatim in later requests (hard requirement for DeepSeek with `tools`, otherwise HTTP 400); during serialization missing `reasoning_content` is omitted while `content` is always present (`null` for tool calls).

### 7.2 Manual management and continuations

- Continue a conversation: run again on the same context with new input; or manually append `{"role":"user","content":"..."}` and run (trailing pending user).
- Delete failed turns: remove a whole `assistant(tool_calls)` + matching `tool` group (delete pairs) and continue; deleting one half is auto-repaired (or errors when repair is off).
- Modify system: whatever line 1 says is the system; if modified during a run (e.g. by the model through shell), gish warns at the end on stderr `gish: system message was modified during this run; review the context file`, without restoring or blocking; the next run uses the modified system.
- You can manage context files with git, batch-edit with scripts, etc. (a missing context file is not auto-created; use `--init` or create it manually).

### 7.3 Auto-repair (`[repair]`)

On load (at run start and every loop reload), deterministic repairs run by default and are **atomically written back**, with one warning per change on stderr:

| Case | Default handling (switch true) |
|---|---|
| Missing/invalid/non-system first line | Error, exit 1, file untouched |
| Malformed JSON / unparseable line after line 1 | Delete line and write back; warn `line N: removed invalid JSON line (...)` |
| Orphan `tool` message (no preceding assistant `tool_calls` with matching id) | Delete that tool line; warn `line N: dropped orphan tool message (...)` |
| Assistant `tool_call` without matching `tool` response | Delete that tool_call (if the assistant then has no tool_calls: keep plain text if content exists, otherwise delete the line); warn |
| Multiple `tool_calls` partially matched | Keep matched calls and tool messages, delete the rest |
| Unknown `role` or other uncertain items | Do not repair/delete; send to API as-is (API rejection exits 4) |
| Complete pairs / normal lines | File untouched (original text/format preserved) |

- `invalid_lines = false`: malformed JSON lines after line 1 are not deleted; error with line numbers and exit 1, file untouched, no API request.
- `tool_pairing = false`: any pairing problem is not deleted; list all offending lines and exit 1, file untouched, no API request.
- Ignoring non-first `system` lines is not part of repair switches; repair is idempotent.

## 8. Shell tool and loop

Full contract in [shell.md](shell.md).

### 8.1 Tool parameters and behavior

- Only tool `shell`: `command` (required string) + optional `timeout_s` (seconds, 1..=3600; default 600). Out-of-range (<1, >3600, non-finite) is rejected without running, returning tool result `gish: timeout_s must be between 1 and 3600 seconds, got {value}; command not run`.
- Each call is a fresh process: cwd inherits gish's cwd (`cd` not persisted), env inherited, stdin points to the null device; stdout and stderr are merged.
- Timeouts kill the whole process tree: Unix process group `kill -KILL -pgid`; Windows `taskkill /T /F /PID`.
- Non-zero exit codes are normal results (the model sees `[exit: N, T.Ts]` in the final status line); only argument validation or spawn failure returns an error tool result (`gish: <reason>\n[exit: -1]`).
- Above 100,000 characters, output is middle-truncated to first 50,000 + `\n[gish: output truncated, middle omitted]\n` + last 50,000; full output is saved to system temp dir `gish-output-<pid>-<nanos>.txt` with the path attached to the tool result (temp files are not cleaned up automatically).
- Tool result format:

```text
<merged stdout+stderr output>
[full output: <temp file path>]  # only when truncated
[exit: <code|none>, <time>s]     # normal completion, last line
[timeout: killed after <N>s]     # timeout, replaces the status line
```

No `exit_code:`/`stdout:` header lines; when output is empty only the status line remains. Tool-level errors are uniformly `gish: <reason>\n[exit: -1]`.

### 8.2 Shell resolution

- Supported: bash/zsh/sh/dash/ksh/fish/ash (`<shell> -c <command>`), pwsh (`-NoLogo -NoProfile -NonInteractive -Command`), PowerShell 5.1 (same args + UTF-8/exit-code layer, command via `GISH_SHELL_COMMAND` + `Invoke-Expression`), cmd.exe (`/D /C`).
- When `[runtime] shell` is unset, auto-detect: Unix `$SHELL` (fallback PATH `bash`); Windows `pwsh` → `powershell.exe` → system-directory PowerShell.
- Unknown or nonexistent shell exits 2 before startup; the resolved path is written back to the effective config file (when a config file source exists).

### 8.3 Loop behavior

- Each turn reloads JSONL from disk and calls `POST {base_url}/chat/completions` with `tools=[shell]`, `tool_choice="auto"`, `stream: false`, `model`, `messages`, plus any configured passthrough fields (e.g. `reasoning_effort`, `max_tokens`, `thinking`, `temperature`).
- Plain-text reply: append `{"role":"assistant","content":...,"reasoning_content":...}` and finish.
- Tool calls: only the first `tool_calls` entry is executed (more than one triggers stderr warning `only the first is executed`); invalid JSON arguments or missing `command` injects `gish: invalid tool arguments\n[exit: -1]` and continues the loop.
- Tools disabled (`-nt/--no-tools` or `enable_tools=false`): requests omit `tools`/`tool_choice`, loop ends after one turn; if the server still returns `tool_calls`, warn on stderr and ignore; if context has old `tool`/`tool_calls` messages, warn at startup (file untouched; some providers may reject).
- `max_turns` (default 0=unlimited): reaching a positive limit stops requesting; stderr prints the first 500 chars of the last tool result and `gish: MAX_TURNS reached without final answer`; exit 3; the last tool result remains in JSONL; JSON mode outputs collected messages/usage without appending a final assistant text.
- At end, reload line 1 system and compare hash; mismatch only warns.

## 9. Output and exit codes

### 9.1 stdout / stderr rules

- stdout outputs only user-selected content: default is the model's final answer (plain text); with `--show-tools`/`--show-thinking`, tool commands/model-visible results/reasoning are appended in event order in real time.
- stderr outputs all diagnostics: errors, warnings, repair notices, status messages; in JSON mode errors also go only to stderr while stdout stays empty.
- Plain-text output never includes metadata; `--show-metadata` works only with JSON output (otherwise exit 2: `gish: --show-metadata requires JSON output (--json or [output] format = "json")`).

### 9.2 Plain-text output controls

- Default prints only the final answer; `--show-thinking` outputs `reasoning_content` (dim).
- `--show-tools off` (default) prints no tool info; `call_only` prints tool commands (cyan, raw arguments when parsing fails); `all` additionally prints model-visible tool results (faint gray, distinct from dim reasoning; with status line/truncation marker).
- These switches only affect output, not shell execution or JSONL persistence; `reasoning_content` is always saved and replayed whether shown or not.

### 9.3 JSON output

With `-j/--json` or `[output] format = "json"`, normal completion (final answer or `max_turns` reached) prints one compact JSON object:

```json
{"messages":[{"role":"assistant","content":"final answer"}],"usage":{"prompt_tokens":100,"completion_tokens":10,"prompt_cache_hit_tokens":60,"prompt_cache_miss_tokens":40}}
```

- `messages` contains only **model-generated messages from this run** (no system/user/history), each an OpenAI-native message object: the final assistant is always included (with `reasoning_content` when `--show-thinking`); `tools = "call_only"` adds assistant messages with `tool_calls`; `tools = "all"` also adds matching `tool` messages (model-visible truncated result); only the actually executed first tool_call is recorded.
- `usage` appears only with `--show-metadata` or `[output] metadata = true`; aggregates all turns that reported usage: `prompt_tokens`, `completion_tokens`, `prompt_cache_hit_tokens`, `prompt_cache_miss_tokens` (OpenAI nested `cached_tokens` maps to hit, miss computed as total prompt - hit); `null` if no usage ever received; keys omitted if never present.
- No pending input outputs `{"messages":[]}` (`{"messages":[],"usage":null}` with metadata).
- JSON stdout never contains ANSI colors; on errors no JSON is output, only stderr.

### 9.4 Colors

- `color = "auto"` (default): color only when the corresponding stream is a terminal (redirected/piped streams automatic off; off when `NO_COLOR` non-empty or `TERM=dumb`); `always` forces; `never` disables; JSON stdout never colored; argument-parse errors also honor `--color`.
- stdout by content type: final answer default; reasoning dim; tool results faint gray (darker than dim); tool calls (including raw arguments) cyan.
- stderr by severity: errors red (non-zero exit), warnings yellow (can continue/degrade; `max_turns` warns with exit 3), notices/status default (`created ...`, `obfuscated api_key ...`, `no pending user input...`), hints/details dim (`Try 'gish --help' for usage.`, `last tool result: ...`). Usage errors print the error line plus that single hint; `--init` notices end with `(see \`gish --help\`)`; neither prints the full help automatically.
- Tool execution failures are dim model-visible tool results (`gish: ...` + `[exit: -1]`), not stderr errors.

### 9.5 Exit codes

| Code | Meaning |
|---|---|
| 0 | Success: final text, `--init`, `--obfuscate-key`, `--version`, `--help`, no pending input |
| 1 | Runtime error: I/O, JSONL parse failure/repair errors when repair disabled, provider parse/transport failure, explicit `--obfuscate-key` write failure |
| 2 | Config/usage error: missing `api_key`/`base_url`/`model`, missing/invalid config, missing context file, multiple input sources, action option conflicts/multiple prompt sources, `--init` target context exists, `--show-metadata` with plain text, `--json` conflicts, invalid obfuscated key or decrypt failure |
| 3 | Configured positive `max_turns` reached without final text (unlimited by default never triggers) |
| 4 | Provider returned HTTP non-2xx (stderr includes status code and first 500 chars of body) |

For error messages/examples not listed here see [cli.md](cli.md#key-error-messages).

## 10. Multiple agents and recursion

- **Parallel**: each agent uses its own context file and working directory (reading its own `gish.toml` or using `-f`). Do not share one context file: there is no file lock and concurrent appends are unreliable.
- **Recursion**: the model can run gish directly through shell to dispatch sub-agents; children read `gish.toml` found upward from their working directory (or `-f` in the command). Multiple recursion levels work, but there is no recursion depth or token budget limit; each level adds requests and cost—scope sub-tasks in prompts.
- **Composition**: since state is plain-text JSONL and output is plain text, use git for multi-branch conversations, shell scripts to chain agents, or pipes to feed stdout into other tools.

## 11. Security boundaries, verification, and more docs

- The model can run arbitrary shell commands (including editing the context file); the system hash check only warns without blocking or restoring; the whole context is sent to the configured API; `gish.toml` holds the key—add it to `.gitignore` and restrict permissions.
- Currently unsupported: streaming, parallel tool calls, automatic context compaction, sandbox/approval, session recovery, TUI; full list in [limitations.md](limitations.md).
- Tests and check commands in [testing.md](testing.md); design tradeoffs in [design-notes.md](design-notes.md); publishing in [publishing.md](publishing.md).
