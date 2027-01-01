# Configuration

Requirements in [SPEC.md: Configuration](./SPEC.md#6-configuration). Config has four tables: `[provider]` (model/endpoint/key), `[runtime]` (execution environment), `[output]` (output policy), `[repair]` (context auto-repair switches).

## Config file sources

1. With `--config <path>` (`-f`): use **built-in defaults + that file**; do not read the default `gish.toml` or user config. The file must exist and be valid. (Built-in defaults cover `[runtime]`/`[output]`/`[repair]` only; gish has no vendor defaults for `base_url`/`model`.)
2. Without `--config`, overlay from low to high:
   - Built-in defaults
   - User config `$XDG_CONFIG_HOME/gish/config.toml`, else `~/.config/gish/config.toml` (Windows falls back to `%USERPROFILE%\.config\gish\config.toml`)
   - Project `gish.toml`: walk up from cwd until a directory containing `.git` (checked, then stop) or the filesystem root

Layer overriding: fields present in higher layers override lower layers; absent fields inherit. Missing default config files are ignored silently; unknown sections, unknown keys in `[runtime]`/`[output]`/`[repair]`, or invalid values exit 2 (unknown `[provider]` keys are valid passthrough). Missing/empty `base_url`/`model` error when a run would send a request.

## Layering and inheritance (per key)

Layers from low to high:

1. built-in defaults (`[runtime]`/`[output]`/`[repair]` values; `[provider]` keys unset, no vendor defaults)
2. user config (`$XDG_CONFIG_HOME/gish/config.toml` or `~/.config/gish/config.toml`)
3. nearest project `gish.toml` (walking up to the git root)
4. CLI overrides for a run (`-j`, `-s`/`--stream`, `--show-*`, `--color`, `-nt`/`--no-tools`)

With `-f/--config <file>` only steps 1 + 4 apply (that file is the only config; user/project configs are ignored).

**Every key is inherited and overridden independently**: a higher layer changes only the keys it actually sets; all other keys keep the lower-layer value (or default). There is no whole-table replacement.

| Key kind | Merge rule | Can a higher layer clear/unset it? |
|---|---|---|
| Scalar `[provider]` strings (`api_key`, `base_url`, `model`, `endpoint`) | Higher layer overrides when non-empty | **No**: an empty string (`base_url = ""`) parses as "not set" and keeps the lower-layer value (this is what makes the `--init` template valid before filling it in). Edit the lower layer or use `-f` instead. |
| `[provider] headers` | Merged per header name; higher layer overrides the same name, other headers inherit | No (no null/removal syntax) |
| `[provider]` passthrough keys (`thinking`, `reasoning_effort`, `max_tokens`, `temperature`, …) | Merged per top-level key; a higher layer **replaces the whole value** (shallow: nested objects are not deep-merged) | No |
| `[runtime]` `shell` | Higher layer overrides when non-empty | No (empty string keeps the inherited value) |
| `[runtime]` / `[output]` / `[repair]` booleans (`obfuscate_api_key`, `enable_tools`, `metadata`, `thinking`, `stream`, `invalid_lines`, `tool_pairing`) | Higher layer overrides | Yes: `false` is a real value and overrides a lower `true` |
| `[runtime] max_turns` | Higher layer overrides | Yes: `0` is a real value meaning unlimited and overrides a lower positive limit |
| `[output]` enums (`format`, `tools`, `color`) | Higher layer overrides | n/a |

Example: if user config sets `base_url` and `model`, and project `gish.toml` only sets `model`, the effective config uses project `model` + user `base_url`. If project also sets `thinking = { type = "disabled" }`, it replaces the whole user `thinking` object but leaves user `temperature` (a sibling key) inherited.

CLI overrides (applied after config layering, run only):

- `-j/--json` forces JSON output; `--show-tools <MODE>` overrides `[output] tools`; `--color <MODE>` overrides `[output] color`;
- `--show-thinking`, `--show-metadata`, `-s/--stream` are **OR-ed** with the config booleans (CLI can turn them on but not off); `-nt/--no-tools` forces `enable_tools = false` for the run;
- `-j` + effective `stream = true` is rejected (`streaming output cannot be combined with JSON output`), covering both `-j` with `[output] stream = true` and `--stream` with `[output] format = "json"`.

Write-back targets:

- `api_key` obfuscation writes back to the config file that supplied the effective key (highest layer that set `api_key`);
- the auto-detected absolute shell path writes back to the highest-priority existing config file (project `gish.toml` over user config, or the `--config` file), not necessarily the layer that supplied `shell`;
- both rewrite only the affected line and preserve everything else.

## Fields

```toml
# Model/endpoint/key (all required; gish has no vendor defaults for base_url/model)
[provider]
api_key = "sk-..."            # required to run the agent; missing/empty -> gish: api_key not set in config
                              # obfuscated on first run and written back as gish-enc:<salt>:<base64url> (see below)
base_url = "https://api.deepseek.com"   # required unless endpoint is set; API base URL without /chat/completions
model = "deepseek-flash"      # required; model name
# endpoint = "https://host/v1/chat/completions"   # optional: full URL override (wins over base_url)
# Any other key in [provider] is merged into the request body as-is (passthrough),
# e.g. common optional fields (see templates/providers/<vendor>.toml for vendor-specific ones):
# reasoning_effort = "high"
# max_tokens = 4096
# thinking = { type = "enabled", clear_thinking = false }
# enable_thinking = true
# temperature = 0.7
# stop = ["###"]
headers = { "X-Custom" = "value" }   # optional: extra HTTP headers (inline table of strings)

# Runtime environment (gish's own runtime defaults)
[runtime]
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"  # optional: shell path/name; auto-detected if empty/unset
max_turns = 0                 # optional: max model request turns per run; 0 = unlimited (default), positive = hard limit
obfuscate_api_key = true      # optional: true (default) obfuscates a plaintext api_key and writes it back
enable_tools = true           # optional: false omits tools and runs no tools (plain-text chat)

# Output policy
[output]
format = "text"               # text | json (text default; -j/--json forces json)
metadata = false              # JSON only: include aggregate usage (tokens/cache)
tools = "off"                 # off | call_only | all; see below
thinking = false              # include model reasoning_content in output
stream = false                # stream plain-text output incrementally (cannot be combined with format = "json")
color = "auto"                # auto | always | never (text only; JSON stdout never colored)

# Context auto-repair (both true by default; when false, matching problems error with exit 1 and no file changes)
[repair]
invalid_lines = true          # delete malformed JSON lines after line 1 and write back
tool_pairing = true           # drop unpaired tool / tool_calls messages and write back
```

- `api_key`: read only from config, **no environment variables**; never written to stdout, JSONL, or logs. Missing/empty exits 2 with `gish: api_key not set in config` and sends no request (no pending input exits 0 without requiring a key). Plaintext is obfuscated and written back per `[runtime] obfuscate_api_key` on first run; see "api_key obfuscation" below.
- `base_url` / `model`: **required** when a run would send a request (`base_url` may be omitted if `endpoint` is set). gish has no built-in vendor defaults; missing/empty exits 2 (`gish: base_url not set in config` / `gish: model not set in config`) before any request (no pending input still exits 0). An empty string is treated as "not configured" so `--init` templates parse before being filled in (lower layers can still supply values).
- `endpoint`: optional full chat-completions URL; when set it wins over `base_url`. When unset, the URL is `{base_url}/chat/completions`; a query string on `base_url` is preserved (`https://host/v1?api-version=1` -> `https://host/v1/chat/completions?api-version=1`, useful for Azure-style endpoints).
- `reasoning_effort` / `max_tokens` are ordinary passthrough keys (see below): gish sends them verbatim without validation; vendor docs describe allowed values.
- `shell`: absolute/relative path (recommended) or name in PATH (e.g. `bash`); supports `bash`/`zsh`/`sh`/`dash`/`ksh`/`fish`/`ash` (`-c`), `pwsh`, `powershell.exe` (PowerShell 5.1 UTF-8 layer), `cmd.exe` (`/D /C`). Unknown/missing errors with exit 2 before startup.
- `max_turns`: `0` (or omitted) = unlimited turns (default); positive integer = maximum model requests per run (including the final answer turn). Reaching the limit exits 3.
- `enable_tools`: default `true`. When `false`, requests omit `tools`/`tool_choice`, the model only replies in plain text, and the agent loop ends after one turn; `-nt/--no-tools` overrides to `false` for one run.
- `[repair] invalid_lines` / `tool_pairing`: both default `true`. `invalid_lines` controls deleting/writing back malformed JSON lines after line 1; `tool_pairing` controls deleting/writing back orphan `tool` messages, `tool_calls` missing a `tool` response, partial pairings, etc. With the corresponding switch off, load fails with exit 1 (message includes line numbers and `repair.<name> is false`), file stays as-is, no API request. Ignoring non-first `system` lines is not covered by repair. See [context.md](context.md#context-auto-repair-delete-first).
- `obfuscate_api_key`: default `true`. When `true`, a plaintext `api_key` is obfuscated before the request and written back to the config file that supplies the key; an already-obfuscated key is always decrypted for use regardless of the switch. When `false`, no automatic write-back.
- `format`: `text` or `json`; CLI `-j/--json` forces json.
- `metadata`: JSON only; if effective output is text and `--show-metadata`/`metadata = true`, gish errors before startup (exit 2).
- `tools`: `off` (default, no tool output), `call_only` (tool call commands only), `all` (commands + model-visible tool results); no results-only mode. Applies to both plain-text and JSON output.
- `thinking`: whether to include model `reasoning_content`; the final reply is always output.
- `stream`: default `false`. When `true`, requests set `stream: true` and plain-text output is printed incrementally as SSE deltas arrive (text and, with `thinking`, reasoning). Requires text output: `stream` combined with JSON output (`-j` or `format = "json"`) is a usage error (exit 2). `--stream` forces it for one run. Streaming does not request `stream_options`/usage; tool calls are still buffered until the stream ends and only the first tool call runs; interrupted streams report an error and never append a partial assistant message (see [limitations.md](limitations.md)). Providers that ignore `stream` and return `application/json` are handled like a normal non-streaming reply.
- `color`: `auto` decides per stream TTY (off for non-terminal, non-empty `NO_COLOR`, or `TERM=dumb`); `always` forces color (except JSON stdout); `never` disables. No extra dependencies (raw ANSI; Windows terminals try enabling VT mode).
- CLI `--show-metadata` / `--show-tools` / `--show-thinking` / `--stream` merge with `[output]`: `--show-tools` overrides config when given; bool flags OR with config.
- Parser supports `[provider]`/`[runtime]`/`[output]`/`[repair]`, `#` comments, double-quoted strings (`\"` `\\` `\n` `\t` escapes), `true|false`, integers (negative allowed for passthrough), floats, single-line arrays, single-line inline tables; legacy table `[gish]` is no longer recognized. Unsupported syntax errors with a line number: single-quoted/multiline strings, dates, `nan`/`inf`, dotted keys, nested sections such as `[provider.headers]`, duplicate keys within a section. There is no JSON `null` (TOML has none).

## Provider passthrough fields and headers

Any key in `[provider]` that gish does not recognize is passed through unchanged to the **top level of the request body**. This adapts gish to provider-specific switches without code changes, for example `thinking = { type = "enabled", clear_thinking = false }` (GLM/Doubao/Spark), `enable_thinking = true` (Qwen/Kimi), `temperature = 0.7`, `top_p = 0.95`, `stop = ["###"]`, `max_completion_tokens = 2048`, `stream_options = { include_usage = true }`.

Merge order for one request body (per key; later wins):

1. passthrough entries (project `gish.toml` overrides user config per key; nested objects are replaced wholesale, not deep-merged);
2. gish-owned fields (`model`; `messages`; `tools` + `tool_choice` only when `enable_tools`; `stream: false`).

The only typed (non-passthrough) `[provider]` keys are `api_key`, `base_url`, `endpoint`, `model`, `headers`. Keys gish owns are **ignored with a stderr warning** if the user writes them: `model` via extras is impossible (it is typed), and `messages`, `tools`, `tool_choice`, `stream` are ignored with a warning. `stream_options` is passed through with a warning because gish normally sends non-streaming requests and some providers may reject it (the warning is suppressed when streaming is enabled for the run).

`headers = { "X-Custom" = "value" }` adds extra HTTP headers (inline table of string values; header names must be valid HTTP tokens; values must not contain CR/LF). `Authorization` and `Content-Type` are managed by gish (`Bearer <api_key>` / `application/json`) and are ignored with a warning if the user sets them; `api_key` remains required. Header names merge per key across layers.

Layering notes: there is no way to **remove** an inherited passthrough key in a higher layer (TOML has no null; edit the lower layer or use `--config <file>`). Warnings are collected once per run and printed to stderr; use `--print-request` to see the exact merged endpoint, headers (masked), and body before sending. Unknown passthrough keys are sent verbatim, so a typo is silently accepted by gish (the provider may ignore it) — check with `--print-request` or `--show-thinking`/`-j --show-metadata`.

## Model names and reasoning_effort

gish has no built-in model names or vendor defaults: `model` and `base_url` must be configured. Model IDs change over time — use the official docs or the fragments in `templates/providers/` (each links its official doc page and a verified date).

`reasoning_effort` is a plain passthrough field; gish sends it verbatim when present and omits it when absent (vendor default applies). Providers map values differently (for example DeepSeek maps `minimal→low`, `medium→high`, `ultra→max`), and some models require different switches (`enable_thinking`, `thinking.type`) — see the vendor template and its docs link.

## Template and initialization

`gish --init` generates a template when config does not exist (existing file is not overwritten and a stderr notice is printed; `-f` chooses the path):

- `[runtime]`, `[output]`, `[repair]` explicitly list all gish defaults with a trailing explanation (detected absolute `shell` path, `max_turns=0`, `obfuscate_api_key=true`, `enable_tools=true`, `format="text"`, `metadata=false`, `tools="off"`, `thinking=false`, `stream=false`, `color="auto"`, `invalid_lines=true`, `tool_pairing=true`);
- `[provider]` has only the three required fields as active, empty values (`api_key = ""`, `base_url = ""`, `model = ""`); fill them in before running (isEmpty counts as not configured, so the template parses but a run exits 2 until `base_url`/`model` are set);
- provider-specific optional fields are not in the `--init` template; use the vendor fragments in [`templates/providers/`](../../templates/providers/README.md) (copy the `[provider]` block into `gish.toml`, or run `gish -f templates/providers/<vendor>.toml`).

## Shell auto-detection and write-back

- When `[runtime] shell` is empty while running the agent: on Windows detect `pwsh` → `powershell.exe` → system-directory PowerShell; on Unix detect `$SHELL` → `bash` in PATH, resolving an absolute path.
- With a config file source, the resolved absolute executable path is written back to `[runtime] shell` of the effective config file (`--config` file > nearest project `gish.toml` > existing user config), keeping other content and comments; names/relative paths are normalized to absolute paths; if the file is not writable, warn on stderr and continue.
- Later runs skip detection; `Current shell: <absolute path> (<type>).` in the tool description stays stable and does not break the cached prompt prefix.

## api_key obfuscation

By default (`[runtime] obfuscate_api_key = true`), when `api_key` is still plaintext, each run obfuscates it before requesting and writes it back to the **config file that supplied the key** (`--config` file, project `gish.toml`, or user config), replacing only the `api_key` line while keeping other settings, comments, and inline comments. Other paths (`--init`, `--version`, no pending input, etc.) never touch the key.

- **Storage format**: `gish-enc:<salt>:<base64url(ciphertext)>`. The `gish-enc:` prefix marks a value that needs decryption; no prefix means plaintext. `salt` is the Unix nanosecond timestamp at obfuscation time (decimal, not secret); `<base64url>` is unpadded ciphertext.
- **Algorithm**: `seed = SHA256(machine_id || salt)`; keystream blocks `SHA256(seed || counter_be_u64)`, truncated to plaintext length and XORed byte-by-byte; `machine_id` comes from the `machine-uid` crate reading the OS machine ID. Decryption uses the exact same process. An obfuscated key is decryptable only on the machine that created it.
- **Detection and errors**: an `api_key` starting with `gish-enc:` but malformed exits 2 (`malformed obfuscated api_key`) and is never treated as plaintext; decrypting to invalid UTF-8 exits 2 (`api_key cannot be decrypted on this machine (machine_id changed or config edited); replace it with the plaintext key`). If migration/reinstall happens to yield valid UTF-8 garbage, it surfaces as HTTP 401 (exit 4).
- **Switch**: `obfuscate_api_key = false` disables write-back (keeps plaintext); an already-obfuscated value in the file is still decrypted for use and never converted back to plaintext. The switch cannot skip decryption.
- **Recovery/rotation**: put the plaintext key back in config (overwrite the obfuscated string or add a new line); the next run obfuscates it again per the switch. Or run `gish --obfuscate-key` immediately (ignores the `obfuscate_api_key` switch, sends no request; an already-obfuscated key is verified and kept). If a read-only `--config` file cannot be written, gish only warns on stderr and still uses the plaintext key for this run.
- **`machine_id` uncertainty**: if unreadable at runtime, skip write-back with a stderr warning (run with plaintext); explicit `--obfuscate-key` exits 2 when it cannot read `machine_id` or decrypt an already-obfuscated key.
- **Threat model**: only prevents plaintext leaks via shoulder-surfing, screenshots, accidental commits, or pasting, and binds the key to this machine; **not encryption**—anyone on the same machine who can read `machine_id` can recover the plaintext.

## Design rationale

- **Four tables**: `[provider]` is model/protocol layer, `[runtime]` execution environment, `[output]` output control, `[repair]` user-data auto-repair switches; output options have clear standalone names, and switching models only requires editing provider or selecting another config file.
- **Explicit template defaults, empty provider required fields**: `[runtime]`/`[output]`/`[repair]` are gish's own defaults, shown explicitly for discoverability; `[provider]` is vendor-side, so only the required empty fields appear there and optional provider parameters live in `templates/providers/`.
- **No built-in vendor defaults**: `base_url`/`model` must be configured; gish does not default to any vendor. `reasoning_effort`/`max_tokens` are not special-cased — they are passthrough keys like any other provider parameter.
- **Unlimited turns by default + optional `max_turns`**: small fixed limits truncate complex tasks; following FreeHand/pi, no limit by default while a positive limit can guard unattended runs (see [design-notes.md](design-notes.md)).
- **No `--api-key`**: keeps keys out of shell history/process lists; the template leaves the required `[provider]` fields active and empty, prompting manual entry.
- **Obfuscation write-back by default**: prevents plaintext keys lingering in config; machine binding + timestamp salt prevents moving precomputed ciphertext; minimal algorithm (no extra format version/verification tag) because recovery after machine changes always means re-entering plaintext, so no tag is needed.
- **Independent output switches**: `metadata`/`tools`/`thinking`/`stream` are mostly orthogonal and only affect stdout display (streaming is plain-text only and conflicts with JSON), never tool execution or context persistence; plain text has no metadata, keeping model content clean.

## Model-related config: what is included and why

| Field | Why configurable |
|---|---|
| `provider.base_url` / `model` / `api_key` | Switch endpoint, model, and account; combine with `-f` for multiple config files |
| `provider.headers` | Extra HTTP headers for providers that need additional non-managed headers |
| passthrough keys (`thinking`, `enable_thinking`, `reasoning_effort`, `max_tokens`, `temperature`, ...) | Any vendor-side request body field; gish forwards it as-is |
| `runtime.shell` / `max_turns` / `enable_tools` | Pin the actual shell (also written into the tool description), cap turns per run, enable/disable the shell tool (plain-text chat) |
| `output.format` / `metadata` / `tools` / `thinking` / `stream` / `color` | Choose plain text/JSON, output granularity, streaming, and terminal color; see [guide.md](guide.md) and [json.md](json.md) |

Still gish-managed (cannot be overridden through passthrough): `messages`, `tools`/`tool_choice` (hard-coded single `shell` tool, not parallel), `stream` (set from `[output] stream` / `--stream`, never from `[provider]`), `Authorization`/`Content-Type` headers. `temperature`/`top_p`/`presence_penalty`/`frequency_penalty` are not sent by default (no effect in DeepSeek thinking mode) but can be passed through per provider.

> OpenAI-compatible providers still differ in base URL paths, model names, thinking switch names (`reasoning_effort` vs `enable_thinking` vs `thinking.type`), and response fields (e.g. Doubao `encrypted_content`); passthrough + `headers` handles these without code changes. Start from a fragment in `templates/providers/` (official docs link + verified date in each file), verify with `--print-request`, and check the official docs for parameters not listed.
