# Configuration

Requirements in [SPEC.md: Configuration](./SPEC.md#6-configuration). Config has four tables: `[provider]` (model/endpoint/key), `[runtime]` (execution environment), `[output]` (output policy), `[repair]` (context auto-repair switches).

## Config file sources

1. With `--config <path>` (`-f`): use **built-in defaults + that file**; do not read the default `gish.toml` or user config. The file must exist and be valid.
2. Without `--config`, overlay from low to high:
   - Built-in defaults
   - User config `$XDG_CONFIG_HOME/gish/config.toml`, else `~/.config/gish/config.toml` (Windows falls back to `%USERPROFILE%\.config\gish\config.toml`)
   - Project `gish.toml`: walk up from cwd until a directory containing `.git` (checked, then stop) or the filesystem root

Layer overriding: fields present in higher layers override lower layers; absent fields inherit. Missing default config files are ignored silently; unknown sections/keys or invalid values exit 2.

## Fields

```toml
# Model/endpoint (provider-side options; commented out in the template)
[provider]
api_key = "sk-..."            # required to run the agent; missing/empty -> gish: api_key not set in config
                              # obfuscated on first run and written back as gish-enc:<salt>:<base64url> (see below)
base_url = "https://api.deepseek.com"
model = "deepseek-flash"
reasoning_effort = "high"     # optional: minimal|low|medium|high|xhigh|max|ultra
max_tokens = 4096             # optional: positive completion token cap; omitted when unset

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
color = "auto"                # auto | always | never (text only; JSON stdout never colored)

# Context auto-repair (both true by default; when false, matching problems error with exit 1 and no file changes)
[repair]
invalid_lines = true          # delete malformed JSON lines after line 1 and write back
tool_pairing = true           # drop unpaired tool / tool_calls messages and write back
```

- `api_key`: read only from config, **no environment variables**; never written to stdout, JSONL, or logs. Missing/empty exits 2 with `gish: api_key not set in config` and sends no request (no pending input exits 0 without requiring a key). Plaintext is obfuscated and written back per `[runtime] obfuscate_api_key` on first run; see "api_key obfuscation" below.
- `max_tokens`: optional cap on one completion; omitted from requests when unset.
- `shell`: absolute/relative path (recommended) or name in PATH (e.g. `bash`); supports `bash`/`zsh`/`sh`/`dash`/`ksh`/`fish`/`ash` (`-c`), `pwsh`, `powershell.exe` (PowerShell 5.1 UTF-8 layer), `cmd.exe` (`/D /C`). Unknown/missing errors with exit 2 before startup.
- `max_turns`: `0` (or omitted) = unlimited turns (default); positive integer = maximum model requests per run (including the final answer turn). Reaching the limit exits 3.
- `enable_tools`: default `true`. When `false`, requests omit `tools`/`tool_choice`, the model only replies in plain text, and the agent loop ends after one turn; `-nt/--no-tools` overrides to `false` for one run.
- `[repair] invalid_lines` / `tool_pairing`: both default `true`. `invalid_lines` controls deleting/writing back malformed JSON lines after line 1; `tool_pairing` controls deleting/writing back orphan `tool` messages, `tool_calls` missing a `tool` response, partial pairings, etc. With the corresponding switch off, load fails with exit 1 (message includes line numbers and `repair.<name> is false`), file stays as-is, no API request. Ignoring non-first `system` lines is not covered by repair. See [context.md](context.md#context-auto-repair-delete-first).
- `obfuscate_api_key`: default `true`. When `true`, a plaintext `api_key` is obfuscated before the request and written back to the config file that supplies the key; an already-obfuscated key is always decrypted for use regardless of the switch. When `false`, no automatic write-back.
- `format`: `text` or `json`; CLI `-j/--json` forces json.
- `metadata`: JSON only; if effective output is text and `--show-metadata`/`metadata = true`, gish errors before startup (exit 2).
- `tools`: `off` (default, no tool output), `call_only` (tool call commands only), `all` (commands + model-visible tool results); no results-only mode. Applies to both plain-text and JSON output.
- `thinking`: whether to include model `reasoning_content`; the final reply is always output.
- `color`: `auto` decides per stream TTY (off for non-terminal, non-empty `NO_COLOR`, or `TERM=dumb`); `always` forces color (except JSON stdout); `never` disables. No extra dependencies (raw ANSI; Windows terminals try enabling VT mode).
- CLI `--show-metadata` / `--show-tools` / `--show-thinking` merge with `[output]`: `--show-tools` overrides config when given; bool flags OR with config.
- Parser supports `[provider]`/`[runtime]`/`[output]`/`[repair]`, `#` comments, strings (`\"` `\\` `\n` `\t` escapes), `true|false`, non-negative integers; legacy table `[gish]` is no longer recognized.

## Model names and reasoning_effort

DeepSeek's current official model names: `deepseek-flash` (DeepSeek-V4.1-Flash) and `deepseek-v4-pro` (DeepSeek-V4-Pro); legacy names `deepseek-v4-flash` and `deepseek-v4-flash-vision-exp` are retired but still accepted. Default `model = "deepseek-flash"`; to use another model, create a separate config file and select it with `--config`.

Mapping from passed `reasoning_effort` to actual effort: `minimal→low`, `low→low`, `medium→high`, `high→high`, `xhigh→high`, `max→max`, `ultra→max`. DeepSeek thinking mode is on by default with effort `high`; when unset gish sends nothing, using the provider default.

## Template and initialization

`gish --init` generates a template when config does not exist (existing file is not overwritten and a stderr notice is printed; `-f` chooses the path):

- `[runtime]`, `[output]`, `[repair]` explicitly list all gish defaults (detected absolute `shell` path, `max_turns=0`, `obfuscate_api_key=true`, `enable_tools=true`, `format="text"`, `metadata=false`, `tools="off"`, `thinking=false`, `color="auto"`, `invalid_lines=true`, `tool_pairing=true`);
- `[provider]` fields are all commented out (including `# api_key`) because they are provider-side options rather than gish runtime defaults; users uncomment and fill them in.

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
- **Explicit template defaults, commented provider**: `[runtime]`/`[output]` are gish's own defaults, shown explicitly for discoverability; `[provider]` is vendor-side, gish only provides built-in fallbacks, so comments mark they are not gish runtime defaults.
- **Unlimited turns by default + optional `max_turns`**: small fixed limits truncate complex tasks; following FreeHand/pi, no limit by default while a positive limit can guard unattended runs (see [design-notes.md](design-notes.md)).
- **No `--api-key`**: keeps keys out of shell history/process lists; the template placeholder comment prompts manual entry.
- **Obfuscation write-back by default**: prevents plaintext keys lingering in config; machine binding + timestamp salt prevents moving precomputed ciphertext; minimal algorithm (no extra format version/verification tag) because recovery after machine changes always means re-entering plaintext, so no tag is needed.
- **Independent output switches**: `metadata`/`tools`/`thinking` are orthogonal and only affect stdout display, never tool execution or context persistence; plain text has no metadata, keeping model content clean.

## Model-related config: what is included and why

| Field | Why configurable |
|---|---|
| `provider.base_url` / `model` / `api_key` | Switch endpoint, model, and account; combine with `-f` for multiple config files |
| `provider.reasoning_effort` | DeepSeek thinking-mode reasoning effort, affecting quality/latency/token cost; unset uses vendor default |
| `provider.max_tokens` | Cap one completion's output tokens to control cost |
| `runtime.shell` / `max_turns` / `enable_tools` | Pin the actual shell (also written into the tool description), cap turns per run, enable/disable the shell tool (plain-text chat) |
| `output.format` / `metadata` / `tools` / `thinking` / `color` | Choose plain text/JSON, output granularity, and terminal color; see [guide.md](guide.md#9-output-and-exit-codes) and [json.md](json.md) |

Not supported: `temperature`/`top_p`/`presence_penalty`/`frequency_penalty` (no effect in DeepSeek thinking mode), `thinking` (not a field of this protocol), `tools`/`tool_choice`/parallel `n` (tool schema hard-coded, v1 not parallel), `stream` (v1 no streaming).

> These fields are not universal across OpenAI-compatible providers (auth headers, endpoint paths, `max_tokens` naming, `reasoning_effort` support all vary); verify before switching.
