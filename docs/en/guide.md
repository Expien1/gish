# gish User Guide

A complete tutorial: this document is enough to learn how to use gish. For exact contracts and edge rules, the topic documents are [cli.md](cli.md), [config.md](config.md), [context.md](context.md), [shell.md](shell.md), and [json.md](json.md); limitations and caveats are listed in [limitations.md](limitations.md).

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
- stdout prints only user-selected content; stderr prints all diagnostics (errors, warnings, notices, hints).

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
| `--format <text\|json\|jsonl>` | none | Output format: `text` (default), `json`, or `jsonl` (overrides `[output] format`) |
| `--stream` / `--no-stream` | `-s` | Stream plain-text output incrementally / force non-streaming (overrides `[output] stream`) |
| `--tool-output <mode>` | none | `off` (default) / `call_only` / `all`; overrides `[output] tools` |
| `--thinking-output` / `--no-thinking-output` | none | Include / exclude model `reasoning_content` in output (overrides `[output] thinking`) |
| `--metadata-output` / `--no-metadata-output` | none | JSON only: include / exclude aggregate `usage` (overrides `[output] metadata`); `--metadata-output` errors with exit 2 under plain text and JSONL |
| `--print-request` | none | Print the request gish would send for the current context and exit; read-only, no network |
| `--dry-run` | none | Simulate the first request **including this run's input** and print it; no writes, no network |
| `--tools` / `--no-tools` | `-nt` | Enable / disable the shell tool, degrading to plain-text chat; overrides `[runtime] enable_tools` |
| `--save` / `--no-save` | none | Write / do not write this run's messages and repairs to the context file (overrides `[runtime] save_context`); `--no-save` keeps everything in memory |
| `--color <mode>` | none | `auto` (default) / `always` / `never` |
| `--help` | `-h` | Print the full help and exit |
| `MESSAGE...` | — | Positional input, same as `--input`; with `--init`, system prompt text or file |

Options may appear before or after the message; use `--` to end option parsing when the message starts with `-`.

`--help` groups options by user intent: Conversation (`MESSAGE...`, `-c`, `--input`, `--tools`/`--no-tools`, `--save`/`--no-save`), Setup (`-f`, `-i`, `--obfuscate-key`), Output (`--format`, `-s`/`--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output`, `--color`), Preview (`--print-request`, `--dry-run`), Info (`-v`, `-h`). Help wraps to `COLUMNS` (default 80), aligns descriptions two spaces after the longest spec (Unix-style columns), and shows long-only paired switches as `--[no-]x` (shorthand for the `--x`/`--no-x` pair; use one, not both).

### 3.2 Conflict rules and error output

Conflicting combinations exit 2 without creating/modifying files, print the first error line, and add one dim hint `Try 'gish --help' for usage.` (the full help is not printed automatically).

Each output/tool option is a **tri-state CLI override**: when specified it overrides the config value in both directions; when omitted the config value applies.

- **Contradictory pairs** (`--stream --no-stream`, `--thinking-output --no-thinking-output`, `--metadata-output --no-metadata-output`, `--tools --no-tools`) are usage errors.
- **`--init`** cannot be combined with `--input`, `--format`, `--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output`, `--tools`/`--no-tools`, `--save`/`--no-save`, `--version`, `--obfuscate-key`, `--print-request`, `--dry-run`; `-c`, `-f`, `--color`, positional prompt args, and stdin are allowed.
- **`--obfuscate-key`** cannot be combined with `--init`, `--version`, `--input`, `--format`, `--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output`, `--tools`/`--no-tools`, `--save`/`--no-save`, positional args, `--print-request`, `--dry-run`; `-c`, `-f`, `--color` are allowed.
- **`--version`** cannot be combined with `--init`, `--obfuscate-key`, `--format`, `--stream`/`--no-stream`, `--print-request`, `--dry-run`; other run options are ignored since version prints and exits.
- **`--format`** cannot be combined with `--init`, `--version`, `--obfuscate-key`, `--print-request`, `--dry-run`; effective structured output (`json`/`jsonl`) plus effective streaming (`--stream` or `[output] stream = true`) is rejected at run time (`gish: streaming output cannot be combined with JSON output`).
- **`--stream`/`--no-stream`** conflict with `--init`, `--version`, `--obfuscate-key`, `--print-request`, `--dry-run`, and with effective structured output (`--format json`/`jsonl` or `[output] format = "json"`/`"jsonl"`). `--tool-output`, `--thinking-output`/`--no-thinking-output`, `--tools`/`--no-tools`, `-c`, `-f`, `--color`, and input sources are allowed.
- **`--print-request`** cannot be combined with `--init`, `--version`, `--obfuscate-key`, `--format`, `--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output`, `--input`, positional `MESSAGE`, `--dry-run`; `-c`, `-f`, `--tools`/`--no-tools`, `--color` are allowed.
- **`--dry-run`** cannot be combined with `--init`, `--version`, `--obfuscate-key`, `--format`, `--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output`, `--print-request`; `-c`, `-f`, `--tools`/`--no-tools`, `--color`, and input sources (`--input`/positional/stdin) are allowed.
- **`--save` / `--no-save`** override `[runtime] save_context` (`--no-save` = run without writing the context file; output format is unaffected); they conflict with each other, `--init`, and `--obfuscate-key`, and are no-ops with previews (`--print-request`/`--dry-run` never write).
- **`--metadata-output`** requires effective `json` output (`--format json` or `[output] format = "json"`); plain-text and JSONL output exit 2 (`--metadata-output requires JSON output (--format json or [output] format = "json")`).
- Argument-parse errors (unknown option, invalid value) also print the error line plus the same one-line hint, honoring `--color` for the error line.

## 4. Initialization: `--init`

`gish --init` creates the context file (default `gish.jsonl`, `-c` changes it) and a config template (default `gish.toml`, `-f` changes it); stdout is empty, stderr prints creation results and next steps ending with `(see \`gish --help\`)`:

- Context exists: exit 2, no overwrite.
- Config template exists: keep the original file, print a yellow warning, exit 0, and still print next-step hints.
- System prompt source (same rules as regular input, choose one):
  1. Positional args: `gish --init prompt.txt` reads an existing file in full (leading UTF-8 BOM stripped); `gish --init "You are ..."` joins multiple args with spaces as literal text; a nonexistent path is treated as literal text.
  2. Piped stdin: `echo "You are ..." | gish --init` (empty stdin does not count).
  3. Neither provided: use the built-in tool-agnostic minimal default prompt.
- Both positional args and stdin: exit 2, no files created.
- The generated context contains only one system message, freely editable. The config template:
  - `[provider]` contains only the three required fields, active and empty: `api_key = ""`, `base_url = ""`, `model = ""` (fill them in before running; empty values count as unset, so the template parses but a run exits 2 until `base_url`/`model` are set);
  - `[runtime]`, `[output]`, `[repair]` explicitly list gish's defaults with trailing explanations, including `stream = false`, and the auto-detected absolute `shell` path;
  - provider-specific optional fields are not in the template; copy them from `templates/providers/<vendor>.toml` (each file links its official docs and a verified date) or run `gish -f templates/providers/<vendor>.toml`.

## 5. Input modes (running tasks)

### 5.1 Three sources (choose one)

1. **Positional args `MESSAGE...`**: multiple args are joined with spaces; if the result is an existing file path, read the file in full, otherwise literal text.
2. **`--input <value>`**: same rules as positional args, no short form. `gish --input "hi"` equals `gish "hi"`.
3. **Piped/redirected stdin**: when stdin is not a terminal, read everything; empty stdin does not count.

Providing multiple sources (e.g. positional + stdin, `--input` + positional) exits 2; no merging or guessing.

### 5.2 Append semantics and pending input

- Recognized input is wrapped as `{"role":"user","content":"..."}` and **appended** (not replaced) to the context file, then gish runs. With `--no-save` / `save_context = false` the message stays in memory and the file is never written.
- With none of the three sources: if the last JSONL line is `role: "user"`, run it as pending input; otherwise print `gish: no pending user input...` on stderr and exit 0 (plain-text and JSONL stdout empty; JSON outputs `{"messages":[]}`, with metadata `{"messages":[],"usage":null}`). This path does not require `api_key`.
- To send literal text identical to an existing filename in the cwd, use piped stdin or append a JSONL line manually.
- Ordering note: for explicit input, gish checks `api_key` and `base_url`/`model` **before** appending the user line (a failing check leaves the file untouched); the pending-input path loads the context first (and may repair it), then checks them.

## 6. Configuration and API key

Complete fields, template, and rules in [config.md](config.md).

### 6.1 Lookup and layering

- With `-f/--config <path>`: built-in defaults + that file; the file must exist and be valid, and no default config is read.
- Without `-f`, overlay low to high: built-in defaults (runtime/output/repair only; no vendor defaults for `base_url`/`model`) → user `$XDG_CONFIG_HOME/gish/config.toml` (else `~/.config/gish/config.toml`; Windows falls back to `%USERPROFILE%\.config\gish\config.toml`) → project `gish.toml` (walk up from cwd to a directory containing `.git` or the filesystem root). Missing files are ignored silently.
- **Every key is inherited and overridden independently**; a higher layer changes only the keys it sets. There is no whole-table replacement. Key points:
  - scalar `[provider]` strings (`api_key`, `base_url`, `model`, `endpoint`) and `[runtime] shell`: an empty string parses as "not set" and keeps the lower-layer value (you cannot clear an inherited value with `""`; edit the lower layer or use `-f`);
  - booleans (`enable_tools`, `obfuscate_api_key`, `save_context`, `metadata`, `thinking`, `stream`, `invalid_lines`, `tool_pairing`) and `max_turns`: `false` / `0` are real values and override lower layers (`max_turns = 0` means unlimited);
  - `headers` merge per header name; passthrough keys merge per top-level key with shallow replacement (nested objects replaced wholesale); inherited map entries cannot be removed;
  - CLI overrides are tri-state and override config in both directions: `--format`, `--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output`, `--tools`/`--no-tools`, `--save`/`--no-save`, `--color`; contradictory pairs are usage errors.
- Unknown config keys in `[runtime]`/`[output]`/`[repair]`, unknown sections, or invalid values exit 2; unknown `[provider]` keys are passthrough. Legacy `.gish.toml` is no longer recognized.

### 6.2 Four config tables

```toml
[provider]
api_key = "sk-..."          # required; missing/empty -> exit 2; may be stored as gish-enc:...
base_url = "https://api.deepseek.com"   # required unless endpoint is set; API base URL
model = "deepseek-flash"    # required; model name (no built-in vendor defaults)
# endpoint = "https://host/v1/chat/completions"   # optional full URL override (wins over base_url)
# Any other [provider] key is passed through into the request body as-is
# (e.g. reasoning_effort = "high", max_tokens = 4096, thinking = { type = "enabled" },
#  enable_thinking = true, temperature = 0.7); extra headers via headers = { "X-Custom" = "value" }.

[runtime]
shell = "C:\\...\\powershell.exe"  # optional: path or PATH name; auto-detected and written back if unset
max_turns = 1024            # max requests per run (default 1024); 0 = unlimited
max_tool_result_chars = 20000 # max chars kept from one tool result (default); 0 = unlimited
obfuscate_api_key = true    # obfuscate plaintext api_key and write back automatically
enable_tools = true         # false = omit tools, run no tools (plain-text chat)
save_context = true         # false = do not write this run's messages or repairs to the context file

[output]
format = "text"             # text | json | jsonl
metadata = false            # JSON only: aggregate usage
tools = "off"               # off | call_only | all
thinking = false            # output reasoning_content
stream = false              # stream plain-text output (not with json/jsonl output)
color = "auto"              # auto | always | never

[repair]
invalid_lines = true        # delete malformed JSON lines after line 1 and write back
tool_pairing = true         # drop unpaired tool / tool_calls messages and write back
```

- `api_key` / `base_url` / `model`: read from config only; `api_key` has **no environment variable** fallback, no `--api-key`, and is never written to stdout/JSONL/logs. Missing `api_key` exits 2 (`api_key not set in config`); missing `base_url` (unless `endpoint` is set) or `model` exits 2 (`base_url not set in config` / `model not set in config`) when a run would send a request; no-pending-input still exits 0 without requiring them.
- `endpoint`: optional full chat-completions URL, wins over `base_url`. Otherwise the URL is `{base_url}/chat/completions`; a query string on `base_url` is preserved (`https://host/v1?api-version=1` → `https://host/v1/chat/completions?api-version=1`).
- `shell`: absolute/relative path or PATH name; supports bash/zsh/sh/dash/ksh/fish/ash (`-c`), pwsh, powershell (5.1 UTF-8 layer), cmd; unknown/missing exits 2. When a config file source exists, the resolved absolute path is written back to `[runtime] shell` of the highest-priority existing config file (project over user, or the `--config` file; other lines/comments preserved) and future runs skip detection; the tool description shows `Current shell: <path> (<type>).`.
- `max_turns`: default `1024`; reaching the limit stops requesting and exits 3; `0` = unlimited (see section 10.5).
- `max_tool_result_chars`: default `20000`; bounds the model-visible tool result by middle truncation (equal halves); `0` disables truncation. The full output path is still appended when truncated.
- `enable_tools = false` equals `-nt/--no-tools` (overrides to false for this run only).
- `save_context`: default `true`; `false` (or `--no-save`) is for a temporary round that should not be remembered: it runs against an in-memory snapshot so the context file is not written (no user append, no assistant/tool appends, no repair write-back), and the next run starts from the unchanged file. Config-side write-backs (api_key obfuscation, shell path) still happen. Output format never affects write-back.
- Provider passthrough: any unrecognized `[provider]` key is sent verbatim at the top level of the request body; gish-owned keys written by the user (`messages`, `tools`, `tool_choice`, `stream`) are ignored with a warning; `stream_options` is passed through with a warning when not streaming (the warning is suppressed when streaming is enabled). `headers = { "X-Custom" = "value" }` adds HTTP headers; `Authorization`/`Content-Type` are managed by gish and user values are ignored with a warning. There is no JSON `null`/deletion syntax, and the config parser supports a TOML subset (one-line strings/booleans/numbers/arrays/inline tables; no single-quoted/multiline strings, dates, `nan`/`inf`, dotted keys, nested sections, duplicate keys).
- Model names: no defaults; set `model` from the vendor docs. `reasoning_effort`, `max_tokens`, `thinking`, `enable_thinking`, `temperature`, etc. are ordinary passthrough fields sent verbatim when present and omitted when absent (vendors map values themselves, e.g. DeepSeek `minimal→low`, `medium→high`, `ultra→max`). Start from `templates/providers/<vendor>.toml`.
- Constants not in config: `DEFAULT_TIMEOUT_S=600`, `MAX_TIMEOUT_S=3600`, provider global HTTP timeout 600s, tool schema.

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
- Unknown provider fields on messages or inside `tool_calls`/`function` (e.g. Doubao `encrypted_content`) are preserved verbatim in JSONL and replayed on later requests; gish never interprets them. They also appear in JSON output for the producing run.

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

## 8. Preview: `--print-request` and `--dry-run`

Both print the same format to stdout and exit 0: `POST <url>`, headers with secrets masked (`Authorization: Bearer ***`, or `Bearer <unset>` when no key is set), a blank line, then a pretty JSON body. Both are useful to verify config merging before spending tokens; neither sends a network request.

- **`--print-request`**: previews the request for the **current context file as-is**. It does not accept input (`--input`/`MESSAGE` conflict), loads the context with repair disabled (so a context that needs repair errors with exit 1), does not write anything, does not persist shell/api_key. Missing `base_url`/`model` still error like a real run; unset `api_key` is allowed. Allowed with `-c`, `-f`, `--no-tools`, `--color`.
- **`--dry-run`**: simulates the **first request of a run, including this run's input** (`--input`/positional/stdin, same source rules; multiple sources exit 2). It applies `[repair]` repairs in memory only (warnings printed, file never modified), appends the input to the previewed `messages` in memory only, never persists shell or obfuscates `api_key`, allows an unset `api_key`, and never sends a request. With no input: if the last line is `user` it previews that pending input; otherwise prints the no-pending-input notice and exits 0. `[output]` settings are ignored for the preview; only the first turn is shown (later turns depend on model replies). Allowed with `-c`, `-f`, `--no-tools`, `--color`, and input sources.

Both reflect `[output] stream` in the previewed `stream` field (`--stream` cannot be combined with either).

## 9. Shell tool and loop

Full contract in [shell.md](shell.md).

### 9.1 Tool parameters and behavior

- Only tool `shell`: `command` (required string) + optional `timeout_s` (seconds, 1..=3600; default 600). Out-of-range (<1, >3600, non-finite) is rejected without running, returning tool result `gish: timeout_s must be between 1 and 3600 seconds, got {value}; command not run`.
- Each call is a fresh process: cwd inherits gish's cwd (`cd` not persisted), env inherited, stdin points to the null device; stdout and stderr are merged.
- Timeouts kill the whole process tree: Unix process group `kill -KILL -pgid`; Windows `taskkill /T /F /PID`.
- Non-zero exit codes are normal results (the model sees `[exit: N, T.Ts]` in the final status line); only argument validation or spawn failure returns an error tool result (`gish: <reason>\n[exit: -1]`).
- Above `[runtime] max_tool_result_chars` characters (default 20,000; `0` disables truncation), output is middle-truncated to the first half + `\n[gish: output truncated, middle omitted]\n` + the second half; full output is saved to system temp dir `gish-output-<pid>-<nanos>.txt` with the path attached to the tool result (temp files are not cleaned up automatically).
- Tool result format:

```text
<merged stdout+stderr output>
[full output: <temp file path>]  # only when truncated
[exit: <code|none>, <time>s]     # normal completion, last line
[timeout: killed after <N>s]     # timeout, replaces the status line
```

No `exit_code:`/`stdout:` header lines; when output is empty only the status line remains. Tool-level errors are uniformly `gish: <reason>\n[exit: -1]`.

### 9.2 Shell resolution

- Supported: bash/zsh/sh/dash/ksh/fish/ash (`<shell> -c <command>`), pwsh (`-NoLogo -NoProfile -NonInteractive -Command`), PowerShell 5.1 (same args + UTF-8/exit-code layer, command via `GISH_SHELL_COMMAND` + `Invoke-Expression`), cmd.exe (`/D /C`).
- When `[runtime] shell` is unset, auto-detect: Unix `$SHELL` (fallback PATH `bash`); Windows `pwsh` → `powershell.exe` → system-directory PowerShell.
- Unknown or nonexistent shell exits 2 before startup; the resolved path is written back to the effective config file (when a config file source exists).

### 9.3 Loop behavior

- Each turn reloads the context (from disk, or from the in-memory snapshot when saving is disabled) and calls `POST {url}/chat/completions` (or `endpoint`) with `tools=[shell]`, `tool_choice="auto"`, `model`, `messages`, `stream` (false unless streaming is enabled), plus any configured passthrough fields (e.g. `reasoning_effort`, `max_tokens`, `thinking`, `temperature`).
- Plain-text reply: append `{"role":"assistant","content":...,"reasoning_content":...}` (plus preserved unknown fields) and finish.
- Tool calls: only the first `tool_calls` entry is executed (more than one triggers stderr warning `only the first is executed`); invalid JSON arguments or missing `command` injects `gish: invalid tool arguments\n[exit: -1]` and continues the loop.
- Tools disabled (`-nt/--no-tools` or `enable_tools=false`): requests omit `tools`/`tool_choice`, loop ends after one turn; if the server still returns `tool_calls`, warn on stderr and ignore; if context has old `tool`/`tool_calls` messages, warn at startup (file untouched; some providers may reject).
- `max_turns` (default 1024; 0 = unlimited): reaching the limit stops requesting; stderr prints the first 500 chars of the last tool result and `gish: MAX_TURNS reached without final answer`; exit 3; the last tool result remains in JSONL; JSON mode outputs collected messages/usage without appending a final assistant text.
- At end, reload line 1 system and compare hash; mismatch only warns (with `--no-save` the snapshot cannot change externally, so no warning occurs). `--no-save` does not re-read the file between turns, so edits made by the model to the context file during the run are not seen by later turns.
- Ctrl+C has no custom handling: the process dies with the OS signal exit; the current turn's assistant message is not appended; streaming output already printed stays; on Unix the running shell command (in its own process group) keeps running. See [limitations.md](limitations.md#interruption-ctrlc--sigint).

## 10. Output and exit codes

### 10.1 stdout / stderr rules

- stdout outputs only user-selected content: default is the model's final answer (plain text); with `--tool-output`/`--thinking-output`, tool commands/model-visible results/reasoning are appended in event order in real time; `--format json` prints one JSON document at the end and `--format jsonl` prints one JSON object per line (see [json.md](json.md)).
- stderr outputs all diagnostics: errors, warnings, repair notices, status messages; in JSON/JSONL mode errors also go only to stderr while stdout stays empty.
- Plain-text and JSONL output never include metadata; `--metadata-output` works only with `json` output (otherwise exit 2: `gish: --metadata-output requires JSON output (--format json or [output] format = "json")`).
- Usage errors print the error line plus a single dim `Try 'gish --help' for usage.` hint; the full help is only printed by `-h/--help`.

### 10.2 Plain-text output controls and streaming

- Default prints only the final answer; `--thinking-output` outputs `reasoning_content` (dim).
- `--tool-output off` (default) prints no tool info; `call_only` prints tool commands (cyan, raw arguments when parsing fails); `all` additionally prints model-visible tool results (faint gray, distinct from dim reasoning; with status line/truncation marker).
- These switches only affect output, not shell execution or JSONL persistence; `reasoning_content` is always saved and replayed whether shown or not.
- **Streaming** (`-s/--stream` or `[output] stream = true`): requires plain-text output (conflicts with `json`/`jsonl` output, exit 2). Requests set `stream: true`; text deltas are printed as they arrive (with `thinking`, reasoning deltas print dim first and the style resets before content). Tool-call arguments are buffered until the stream ends and only the first tool call runs; intermediate `content` on a tool-call turn is printed as it arrives (unlike non-streaming, which suppresses it). No `stream_options`/usage is requested. Providers that ignore `stream` and return `application/json` are handled like a normal non-streaming reply. An interrupted stream leaves partial text on stdout, exits 1, and never appends a partial assistant message. Streaming is suppressed from the `stream_options` warning.

### 10.3 JSON output

With `--format json` or `[output] format = "json"`, normal completion (final answer or `max_turns` reached) prints one compact JSON object:

```json
{"messages":[{"role":"assistant","content":"final answer"}],"usage":{"prompt_tokens":100,"completion_tokens":10,"prompt_cache_hit_tokens":60,"prompt_cache_miss_tokens":40}}
```

- `messages` contains only **model-generated messages from this run** (no system/user/history), each an OpenAI-native message object: the final assistant is always included (with `reasoning_content` when `--thinking-output`); `tools = "call_only"` adds assistant messages with `tool_calls`; `tools = "all"` also adds matching `tool` messages (model-visible truncated result); only the actually executed first tool_call is recorded. Unknown provider fields are preserved verbatim.
- `usage` appears only with `--metadata-output` or `[output] metadata = true`; aggregates all turns that reported usage: `prompt_tokens`, `completion_tokens`, `prompt_cache_hit_tokens`, `prompt_cache_miss_tokens` (OpenAI nested `cached_tokens` maps to hit, miss computed as total prompt - hit); `null` if no usage ever received; keys omitted if never present.
- No pending input outputs `{"messages":[]}` (`{"messages":[],"usage":null}` with metadata).
- JSON stdout never contains ANSI colors; on errors no JSON is output, only stderr. JSON output never streams (see 10.2).

### 10.3b JSONL output

With `--format jsonl` or `[output] format = "jsonl"`, normal completion prints the same filtered message set as `json.messages`, one compact JSON object per line (no wrapper, no `usage`; `--metadata-output` is rejected with exit 2). Rules: the `user` message is input and never printed; `tools = "off"` drops assistant `tool_calls` objects and their `tool` responses together (tool pairing preserved); `tools = "all"` keeps both; `tools = "call_only"` keeps its original meaning (assistant `tool_calls` without `tool` responses—not guaranteed to be a valid standalone context); with `thinking` off, `reasoning_content` is stripped and an assistant object left empty (no tool_calls, empty/null content, no provider extra fields) is omitted entirely (`tool` objects are never dropped); `--thinking-output` + `--tool-output all` prints lines byte-identical to the model-generated lines appended to the context file. No pending input prints zero lines; errors leave stdout empty; stdout is never colored or streamed. See [json.md](json.md).

### 10.4 Colors

- `color = "auto"` (default): color only when the corresponding stream is a terminal (redirected/piped streams automatic off; off when `NO_COLOR` non-empty or `TERM=dumb`); `always` forces; `never` disables; JSON stdout never colored; argument-parse errors also honor `--color`.
- stdout by content type: final answer default; reasoning dim; tool results faint gray (darker than dim, so reasoning and tool output stay distinguishable); tool calls (including raw arguments) cyan.
- stderr by severity: errors red (non-zero exit), warnings yellow (can continue/degrade; `max_turns` warns with exit 3), notices/status default (`created ...`, `obfuscated api_key ...`, `no pending user input...`), hints/details dim (`Try 'gish --help' for usage.`, `last tool result: ...`).
- Tool execution failures are model-visible tool results (faint gray on stdout; `gish: ...` + `[exit: -1]`), not stderr errors.

### 10.5 Exit codes

| Code | Meaning |
|---|---|
| 0 | Success: final text, `--init`, `--obfuscate-key`, `--version`, `--help`, `--print-request`, `--dry-run`, or no pending input |
| 1 | Runtime error: I/O, JSONL parse failure/repair errors when repair disabled, provider parse/transport failure, stream interruption, explicit `--obfuscate-key` write failure |
| 2 | Config/usage error: missing `api_key`/`base_url`/`model`, missing/invalid config, context file missing, multiple input sources, option conflicts/multiple prompt sources, `--init` target context exists, `--metadata-output` without `json` output, structured output+streaming, invalid obfuscated key or decrypt failure |
| 3 | `max_turns` reached without final text (default 1024; `0` = unlimited) |
| 4 | Provider returned HTTP non-2xx (stderr includes status code and first 500 chars of body) |

For representative error messages see [cli.md](cli.md#key-error-messages).

## 11. Multiple agents and recursion

- **Parallel**: each agent uses its own context file and working directory (reading its own `gish.toml` or using `-f`). Do not share one context file: there is no file lock and concurrent appends are unreliable.
- **Recursion**: the model can run gish directly through shell to dispatch sub-agents; children read `gish.toml` found upward from their working directory (or `-f` in the command). Multiple recursion levels work, but there is no recursion depth or token budget limit; each level adds requests and cost—scope sub-tasks in prompts.
- **Composition**: since state is plain-text JSONL and output is plain text, use git for multi-branch conversations, shell scripts to chain agents, or pipes to feed stdout into other tools.

## 12. Known limitations (quick reference)

- No parallel tool calls (only the first `tool_calls` entry runs); no automatic context compaction; no session database/TUI; no sandbox/approval; no cost/budget control.
- Streaming is plain-text only; JSON/JSONL output is buffered; interrupted streams may leave partial stdout and never append a partial message.
- Ctrl+C has no cleanup handlers: on Unix a running shell command continues in the background; the dim reasoning styling may remain active after interruption during reasoning (`reset` to recover).
- Only OpenAI Chat Completions-compatible providers are supported (no Anthropic/Gemini native or Responses API); provider quirks beyond passthrough/headers require manual verification.
- See [limitations.md](limitations.md) for the complete list and caveats.
