# Configuration

Requirements in [SPEC.md: Configuration](./SPEC.md#6-configuration). Config has four tables: `[provider]` (model/endpoint/key plus passthrough), `[runtime]` (execution environment), `[output]` (output policy), `[repair]` (context auto-repair switches). Design rationale lives in [design-notes.md](design-notes.md).

## Sources and layering (per key)

With `--config <path>` (`-f`): use **built-in defaults + that file**; the file must exist and be valid, and neither the default `gish.toml` nor the user config is read.

Without `--config`, layers from low to high:

1. built-in defaults (`[runtime]`/`[output]`/`[repair]` values; `[provider]` keys unset—gish has no vendor defaults for `base_url`/`model`)
2. user config: `$XDG_CONFIG_HOME/gish/config.toml`, else `~/.config/gish/config.toml` (Windows falls back to `%USERPROFILE%\.config\gish\config.toml`)
3. nearest project `gish.toml`: walk up from cwd until a directory containing `.git` (checked, then stop) or the filesystem root
4. CLI overrides for a run (see below)

Missing config files are ignored silently. Unknown sections, unknown keys in `[runtime]`/`[output]`/`[repair]`, or invalid values exit 2; unknown `[provider]` keys are valid passthrough. Missing/empty `base_url` (unless `endpoint` is set) or `model` error when a run would send a request.

**Every key is inherited and overridden independently**; a higher layer changes only the keys it actually sets (no whole-table replacement):

| Key kind | Merge rule | Can a higher layer clear/unset it? |
|---|---|---|
| Scalar `[provider]` strings (`api_key`, `base_url`, `model`, `endpoint`) | Higher layer overrides when non-empty | **No**: an empty string (`base_url = ""`) parses as "not set" and keeps the lower-layer value (this is why the `--init` template parses before being filled in). Edit the lower layer or use `-f`. |
| `[provider] headers` | Merged per header name; higher layer overrides the same name, other headers inherit | No |
| `[provider]` passthrough keys (`thinking`, `reasoning_effort`, `max_tokens`, `temperature`, …) | Merged per top-level key; a higher layer **replaces the whole value** (shallow: nested objects are not deep-merged) | No |
| `[runtime] shell` | Higher layer overrides when non-empty | No (empty string keeps the inherited value) |
| Booleans (`obfuscate_api_key`, `enable_tools`, `save_context`, `metadata`, `thinking`, `stream`, `invalid_lines`, `tool_pairing`) | Higher layer overrides | Yes: `false` is a real value and overrides a lower `true` |
| `[runtime] max_turns` | Higher layer overrides | Yes: `0` is a real value meaning unlimited and overrides a lower positive limit |
| `[output]` enums (`format`, `tools`, `color`) | Higher layer overrides | n/a |

Example: user config sets `base_url` and `model`; project `gish.toml` only sets `model` → effective config uses project `model` + user `base_url`. If project also sets `thinking = { type = "disabled" }`, it replaces the whole user `thinking` object but leaves user `temperature` (a sibling key) inherited.

CLI overrides (applied after config layering, run only):

- CLI values are **tri-state overrides**: when given they override the config value in both directions; when omitted the config value applies. `--format <text|json|jsonl>` overrides `format`; `--tool-output <MODE>` overrides `tools`; `--color <MODE>` overrides `color`;
- `--stream`/`--no-stream` overrides `stream`; `--thinking-output`/`--no-thinking-output` overrides `thinking`; `--metadata-output`/`--no-metadata-output` overrides `metadata`; `--tools`/`--no-tools` overrides `enable_tools`; `--save`/`--no-save` overrides `save_context`. Contradictory pairs on the CLI are usage errors;
- effective structured format (`json`/`jsonl`) combined with effective `stream = true` is rejected (`streaming output cannot be combined with JSON output`), covering `--format json`/`jsonl` with `[output] stream = true` and `--stream` with `[output] format = "json"`/`"jsonl"`; `--metadata-output` requires effective `json` output.

Write-back targets:

- `api_key` obfuscation writes back to the config file that supplied the effective key (highest layer that set `api_key`);
- the auto-detected absolute shell path writes back to the highest-priority existing config file (project `gish.toml` over user config, or the `--config` file), not necessarily the layer that supplied `shell`;
- both rewrite only the affected line and preserve everything else; write-back failure warns and continues (explicit `--obfuscate-key` write failure exits 1).

## Fields

```toml
# Provider (required unless noted; gish has no vendor defaults)
[provider]
api_key = "sk-..."            # required to run the agent; missing/empty -> gish: api_key not set in config
                              # obfuscated on first run and written back as gish-enc:<salt>:<base64url> (see below)
base_url = "https://api.deepseek.com"   # required unless endpoint is set; API base URL without /chat/completions
model = "deepseek-flash"      # required; model name
# endpoint = "https://host/v1/chat/completions"   # optional full URL override (wins over base_url)
# Any other key in [provider] is merged into the request body as-is (passthrough),
# e.g. common optional fields (see templates/providers/<vendor>.toml for vendor-specific ones):
# reasoning_effort = "high"
# max_tokens = 4096
# thinking = { type = "enabled", clear_thinking = false }
# enable_thinking = true
# temperature = 0.7
# stop = ["###"]
headers = { "X-Custom" = "value" }   # optional: extra HTTP headers (inline table of strings)

# Runtime environment
[runtime]
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"  # optional: shell path/name; auto-detected if empty/unset
max_turns = 1024              # max model request turns per run (default 1024); 0 = unlimited
max_tool_result_chars = 20000 # max chars kept from one tool result (default 20000); 0 = unlimited
obfuscate_api_key = true      # true (default) obfuscates a plaintext api_key and writes it back
enable_tools = true           # false omits tools and runs no tools (plain-text chat)
save_context = true           # false = do not write this run's messages or repairs to the context file

# Output policy
[output]
format = "text"               # text | json | jsonl (text default; --format overrides)
metadata = false              # JSON only: include aggregate usage (tokens/cache)
tools = "off"                 # off | call_only | all
thinking = false              # include model reasoning_content in output
stream = false                # stream plain-text output incrementally (cannot be combined with json/jsonl output)
color = "auto"                # auto | always | never (text only; JSON stdout never colored)

# Context auto-repair (both true by default; when false, matching problems error with exit 1 and no file changes)
[repair]
invalid_lines = true          # delete malformed JSON lines after line 1 and write back
tool_pairing = true           # drop unpaired tool / tool_calls messages and write back
```

- `api_key`: read only from config, **no environment variables**; never written to stdout, JSONL, or logs. Missing/empty exits 2 (`gish: api_key not set in config`) and sends no request (no pending input exits 0 without requiring a key). Plaintext is obfuscated and written back per `[runtime] obfuscate_api_key` on first run; see "api_key obfuscation" below.
- `base_url` / `model`: **required** when a run would send a request (`base_url` may be omitted if `endpoint` is set). Missing/empty exits 2 (`gish: base_url not set in config` / `gish: model not set in config`) before any request (no pending input still exits 0). Empty strings parse as "unset" so templates are valid before being filled in, and lower layers may still supply the value.
- `endpoint`: optional full chat-completions URL; wins over `base_url`. When unset the URL is `{base_url}/chat/completions`; a query string on `base_url` is preserved (`https://host/v1?api-version=1` → `https://host/v1/chat/completions?api-version=1`).
- `headers`: extra HTTP headers (inline table of string values; names must be valid HTTP tokens; values must not contain CR/LF). `Authorization` and `Content-Type` are managed by gish (`Bearer <api_key>` / `application/json`) and user values are ignored with a warning; `api_key` remains required.
- `shell`: absolute/relative path or PATH name (supports `bash`/`zsh`/`sh`/`dash`/`ksh`/`fish`/`ash`, `pwsh`, `powershell.exe`, `cmd.exe`); unknown/missing exits 2 before startup. Detection and execution rules live in [shell.md](shell.md); write-back destination is in "Sources and layering" above.
- `max_turns`: default `1024`; positive integer = maximum model requests per run (including the final answer turn), reaching it exits 3; `0` = unlimited. The finite default caps runaway loops while staying far above normal task lengths.
- `max_tool_result_chars`: default `20000`; maximum characters kept from one tool result (middle-truncated, equal halves); `0` disables truncation. Full output above the limit is still saved to a temp file (see [shell.md](shell.md)).
- `enable_tools`: default `true`. When `false`, requests omit `tools`/`tool_choice`, the model only replies in plain text, and the agent loop ends after one turn; CLI `--tools` / `-nt/--no-tools` overrides it in either direction for one run.
- `save_context`: default `true` (CLI: `--save`/`--no-save`). Set `false` for a temporary round that should not become part of the session: the run loads the context file once into memory and never writes it (user input, assistant/tool appends, and `[repair]` fixes stay in memory), so the next run starts from the unchanged file and the model does not remember the round. Config-side write-backs (api_key obfuscation, auto-detected shell path) still happen. Output format is independent of this switch. Because the file is not re-read between turns in this mode, edits the model makes to the context file through shell during the run are not seen by later turns; system-hash checks pass trivially. `--print-request`/`--dry-run` never write anyway, so the flag has no effect there.
- `obfuscate_api_key`: default `true`. When `true`, a plaintext `api_key` is obfuscated before the request and written back to the config file that supplies the key; an already-obfuscated key is always decrypted for use regardless of the switch. When `false`, no automatic write-back. See "api_key obfuscation" below.
- `format`: `text`, `json`, or `jsonl`; CLI `--format <text|json|jsonl>` overrides it in either direction. Output format only changes how stdout is serialized; it never affects context write-back.
- `metadata`: `json` only; if effective output is `text` or `jsonl` and metadata is enabled (config or `--metadata-output`), gish errors before startup (exit 2).
- `tools`: `off` (default, no tool output), `call_only` (tool call commands only), `all` (commands + model-visible tool results); no results-only mode. Applies to plain-text, JSON, and JSONL output; CLI `--tool-output <mode>` overrides it.
- `thinking`: whether to include model `reasoning_content` in output (CLI: `--thinking-output`/`--no-thinking-output`); the final reply is always output. With streaming, reasoning deltas are printed dim before content.
- `stream`: default `false` (CLI: `--stream`/`--no-stream`). When effective `true`, requests set `stream: true` and plain-text output is printed incrementally as SSE deltas arrive (text and, with `thinking`, reasoning). Requires text output: streaming with effective structured output (`--format json`/`jsonl` or `format = "json"`/`"jsonl"`) is a usage error (exit 2). Streaming does not request `stream_options`/usage; tool calls are buffered until the stream ends and only the first tool call runs; interrupted streams report an error and never append a partial assistant message. Providers that ignore `stream` and return `application/json` are handled like a normal non-streaming reply. Caveats in [limitations.md](limitations.md).
- `color`: `auto` decides per stream TTY (off for non-terminal, non-empty `NO_COLOR`, or `TERM=dumb`); `always` forces color (except JSON stdout); `never` disables. Color scheme details in [cli.md](cli.md#output-and-diagnostics).
- `[repair] invalid_lines` / `tool_pairing`: both default `true`. With the corresponding switch off, load fails with exit 1 (message includes line numbers and `repair.<name> is false`), file stays as-is, no API request. Ignoring non-first `system` lines is not covered by repair. Full repair table in [context.md](context.md#context-auto-repair-delete-first).
- Parser supports `[provider]`/`[runtime]`/`[output]`/`[repair]`, `#` comments, double-quoted strings (`\"` `\\` `\n` `\t` escapes), `true|false`, integers (negative allowed for passthrough), floats, single-line arrays, single-line inline tables; legacy table `[gish]` is no longer recognized. Unsupported syntax errors with a line number: single-quoted/multiline strings, dates, `nan`/`inf`, dotted keys, nested sections such as `[provider.headers]`, duplicate keys within a section. There is no JSON `null` (TOML has none).

## Provider passthrough fields and headers

Any key in `[provider]` that gish does not recognize is passed through unchanged to the **top level of the request body**. This adapts gish to provider-specific switches without code changes, for example `thinking = { type = "enabled", clear_thinking = false }` (GLM/Doubao/Spark), `enable_thinking = true` (Qwen/Kimi), `reasoning_effort = "high"`, `max_tokens = 4096`, `temperature = 0.7`, `top_p = 0.95`, `stop = ["###"]`, `max_completion_tokens = 2048`, `stream_options = { include_usage = true }`.

Request body merge order (per key; later wins):

1. passthrough entries (project `gish.toml` overrides user config per key; nested objects replaced wholesale, not deep-merged);
2. gish-owned fields (`model`; `messages`; `tools` + `tool_choice` only when `enable_tools`; `stream` from the streaming setting).

The only typed (non-passthrough) `[provider]` keys are `api_key`, `base_url`, `endpoint`, `model`, `headers`. Keys gish owns are **ignored with a stderr warning** if the user writes them: `messages`, `tools`, `tool_choice`, `stream` (and `model` cannot appear as a passthrough key since it is typed). `stream_options` is passed through with a warning because gish normally sends non-streaming requests and some providers may reject it (the warning is suppressed when streaming is enabled for the run).

There is no typed `reasoning_effort`/`max_tokens`: they are ordinary passthrough keys sent verbatim without gish-side validation (vendor docs describe allowed values). Still gish-managed and not overridable through passthrough: `messages`, `tools`/`tool_choice` (hard-coded single `shell` tool, not parallel), `stream`, and the `Authorization`/`Content-Type` headers.

Warnings are collected once per run and printed to stderr; use `--print-request` or `--dry-run` to see the exact merged endpoint, headers (masked), and body before sending. Unknown passthrough keys are sent verbatim, so a typo is silently accepted by gish (the provider may ignore it)—inspect requests with `--print-request`/`--dry-run`, or check behavior with `--thinking-output`/`--format json --metadata-output`.

## Model names and provider switches

gish has no built-in model names or vendor defaults: `model` and `base_url` must be configured. Model IDs change over time — use the official docs or the fragments in `templates/providers/` (each file links its official doc page and a verified date). `reasoning_effort`, `enable_thinking`, `thinking`, `max_tokens`, etc. are plain passthrough fields; gish sends them verbatim when present and omits them when absent (vendor default applies). Providers map values differently (for example DeepSeek maps `minimal→low`, `medium→high`, `ultra→max`).

OpenAI-compatible providers still differ in base URL paths, model names, thinking switch names (`reasoning_effort` vs `enable_thinking` vs `thinking.type`), and response fields (e.g. Doubao `encrypted_content`, which gish preserves verbatim—see [context.md](context.md)). Passthrough + `headers` handles these without code changes. Start from a fragment in `templates/providers/`, verify with `--print-request`, and consult the linked official docs for parameters not listed.

## Template and initialization

`gish --init` generates a template when config does not exist (existing file is not overwritten and a stderr notice is printed; `-f` chooses the path):

- `[runtime]`, `[output]`, `[repair]` explicitly list all gish defaults with trailing explanations (`shell` = detected absolute path, `max_turns=1024`, `max_tool_result_chars=20000`, `obfuscate_api_key=true`, `enable_tools=true`, `save_context=true`, `format="text"`, `metadata=false`, `tools="off"`, `thinking=false`, `stream=false`, `color="auto"`, `invalid_lines=true`, `tool_pairing=true`);
- `[provider]` has only the three required fields as active, empty values (`api_key = ""`, `base_url = ""`, `model = ""`); fill them in before running (empty counts as not configured, so the template parses but a run exits 2 until `base_url`/`model` are set);
- provider-specific optional fields are not in the `--init` template; use the vendor fragments in `templates/providers/` (copy the `[provider]` block into `gish.toml`, or run `gish -f templates/providers/<vendor>.toml`).

## Shell auto-detection and write-back

- When `[runtime] shell` is empty while running the agent: detection order is Windows `pwsh` → `powershell.exe` → system-directory PowerShell; Unix `$SHELL` → `bash` in PATH, resolving an absolute path (details in [shell.md](shell.md)).
- With a config file source, the resolved absolute path is written back to `[runtime] shell` of the highest-priority existing config file (`--config` file > nearest project `gish.toml` > existing user config), keeping other content and comments; names/relative paths are normalized to absolute paths; if the file is not writable, warn on stderr and continue.
- Later runs skip detection; `Current shell: <absolute path> (<type>).` in the tool description stays stable and does not break the cached prompt prefix.

## api_key obfuscation

By default (`[runtime] obfuscate_api_key = true`), when `api_key` is still plaintext, each run obfuscates it before requesting and writes it back to the **config file that supplied the key** (`--config` file, project `gish.toml`, or user config), replacing only the `api_key` line while keeping other settings, comments, and inline comments. Other paths (`--init`, `--version`, `--print-request`, `--dry-run`, no pending input, etc.) never touch the key.

- **Storage format**: `gish-enc:<salt>:<base64url(ciphertext)>`. The `gish-enc:` prefix marks a value that needs decryption; no prefix means plaintext. `salt` is the Unix nanosecond timestamp at obfuscation time (decimal, not secret); `<base64url>` is unpadded ciphertext.
- **Algorithm**: `seed = SHA256(machine_id || salt)`; keystream blocks `SHA256(seed || counter_be_u64)`, truncated to plaintext length and XORed byte-by-byte; `machine_id` comes from the `machine-uid` crate reading the OS machine ID. Decryption uses the exact same process. An obfuscated key is decryptable only on the machine that created it.
- **Detection and errors**: an `api_key` starting with `gish-enc:` but malformed exits 2 (`malformed obfuscated api_key`) and is never treated as plaintext; decrypting to invalid UTF-8 exits 2 (`api_key cannot be decrypted on this machine (machine_id changed or config edited); replace it with the plaintext key`). If migration/reinstall happens to yield valid UTF-8 garbage, it surfaces as HTTP 401 (exit 4).
- **Switch**: `obfuscate_api_key = false` disables write-back (keeps plaintext); an already-obfuscated value in the file is still decrypted for use and never converted back to plaintext. The switch cannot skip decryption.
- **Recovery/rotation**: put the plaintext key back in config; the next run obfuscates it again per the switch. Or run `gish --obfuscate-key` immediately (ignores the `obfuscate_api_key` switch, sends no request; an already-obfuscated key is verified and kept). If a read-only `--config` file cannot be written, gish only warns on stderr and still uses the plaintext key for this run.
- **`machine_id` uncertainty**: if unreadable at runtime, skip write-back with a stderr warning (run with plaintext); explicit `--obfuscate-key` exits 2 when it cannot read `machine_id` or decrypt an already-obfuscated key.
- **Threat model**: only prevents plaintext leaks via shoulder-surfing, screenshots, accidental commits, or pasting, and binds the key to this machine; **not encryption**—anyone on the same machine who can read `machine_id` can recover the plaintext.
