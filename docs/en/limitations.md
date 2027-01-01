# Known Boundaries and Caveats

This document lists gish's known boundaries, caveats, and notes (reference checklist); for exact contracts see the topic docs (index in [README](../../README.md#documentation-index)).

## Interruption (Ctrl+C / SIGINT)

gish installs **no signal handlers** (no `ctrlc`/`libc` dependency, no cleanup hooks), so Ctrl+C terminates the process immediately with the OS default action. Exit status is the shell's usual signal exit (Unix 130 = 128+SIGINT; Windows `STATUS_CONTROL_C_EXIT` / 0xC000013A); gish prints no cancellation message of its own.

- **No half message is persisted**: the assistant message is appended only after a complete response; on Ctrl+C during a request (streaming or not) the current turn is not written. Previously completed turns and the user input already appended (for `--input`/positional/stdin runs) stay on disk. Re-running `gish` with no input continues from that pending user message; passing the same input again appends a duplicate user message.
- **Non-streaming**: while waiting for the response nothing of the current turn has been printed yet (earlier turns' `--show-tools`/`--show-thinking` output stays). A context line whose append was interrupted mid-write can be left malformed; the default `[repair] invalid_lines = true` removes it on the next load (turn repair off to make it an error instead). Atomic rewrite paths (context repair, config write-back) use temp file + rename, so an interruption can leave a `.tmp` file behind but never a half-written file.
- **Streaming**: text/reasoning deltas already printed to stdout stay there (no trailing newline is added); the stream is not finalized and no assistant message is appended. If Ctrl+C hits while reasoning is being printed with colors, the DIM ANSI sequence is never reset, so the terminal may stay dim until another command resets it (`reset`).
- **During a shell tool call (Unix)**: gish runs each command in its own process group (`process_group(0)`) so timeouts can kill the whole tree. Terminal Ctrl+C only reaches gish's process group, so **the child command keeps running in the background** (e.g. `sleep 300` survives; a server keeps holding its port). On Windows children share the console and normally also receive Ctrl+C, though grandchildren are not guaranteed.
- No sandbox/rollback: shell side effects already performed in earlier turns are not undone by an interruption.

## Security and trust boundaries

- The model can run arbitrary shell commands, including modifying the context file itself; the system-hash check only warns on stderr at the end of a run—it does not block or restore, and there is no sandbox or approval flow.
- The full context history is sent to the configured API; do not put sensitive data in it.
- The API key lives in `gish.toml`: restrict file permissions and add it to `.gitignore`; environment variables such as `DEEPSEEK_API_KEY` are not read.
- `api_key` obfuscation is **not encryption**: anyone who can read `machine_id` on the same machine can recover it; after moving machines or reinstalling, decryption fails and you must put the plaintext key back into the config (setting `[runtime] obfuscate_api_key = false` only disables automatic write-back and cannot decrypt existing ciphertext). Invalid prefix exits 2; on another machine the result may happen to be valid UTF-8 garbage, which just surfaces as HTTP 401 (exit 4). Explicit `--obfuscate-key` exits 2 if `machine_id` fails; at runtime it warns and keeps plaintext.
- Unsigned/unnotarized Windows/macOS release binaries may be blocked by the OS (see `publishing.md`).

## Feature boundaries (not supported)

- Streaming (`[output] stream = true` / `--stream`) is plain-text only (JSON output requires buffering and is rejected with streaming). Tool-call arguments are buffered until the stream ends; only the first tool call still runs. Streaming does not request `stream_options`/usage, so usage aggregation remains unavailable in streaming mode. Vendor SSE differences (`[DONE]` may be missing, comment keep-alives, unknown delta fields merged by simple rules, `Content-Type` fallback to JSON) are handled defensively but not verified against every provider.
- With streaming, an interrupted stream may leave partial text on stdout while exiting 1; the partial assistant message is never appended to the context. In streaming mode, intermediate `content` returned on a tool-call turn is printed as it arrives (non-streaming mode suppresses it on tool turns).
- SSE delta-level unknown fields are accumulated heuristically (strings concatenated, arrays extended, objects shallow-merged, other values last-wins); some providers may require different replay semantics — verify with `--stream` on your provider.
- No parallel tool calls: when the model returns multiple `tool_calls`, only the first runs, the rest are ignored with a stderr warning.
- No automatic context compaction: long sessions require manual JSONL editing or shortening history; `max_turns` is only an optional turn cap.
- No session database/recovery, no TUI, no multi-provider abstraction layer, no cost/budget control (compute from JSON usage externally), no automatic AGENTS.md/SYSTEM.md loading.
- No sandbox/permission approval; no recursion depth or token budget—models can recursively invoke gish through shell, adding requests and cost per level; scope sub-tasks in prompts.
- Concurrent runs on the same context file have no file lock and results are not guaranteed; multiple agents must use separate context files and working directories.
- Only the OpenAI Chat Completions wire shape is supported (no Anthropic Messages / Gemini native / Responses API). Provider-specific body fields are handled by `[provider]` passthrough and extra `headers`, so Chinese OpenAI-compatible providers work by configuration; only DeepSeek is tested—verify endpoint path, model names, and thinking switches per provider using the fragments in `templates/providers/` (each links official docs and a verified date; templates are documentation, not code, and can go stale).
- `base_url` (unless `endpoint` is set) and `model` have no built-in vendor defaults and are required at run time (missing/empty exits 2 before any request; `endpoint` is an optional full URL override that wins over `base_url`); empty strings parse as "unset" so `--init` templates are valid before being filled in.
- `Authorization`/`Content-Type` headers and the body keys `messages`/`tools`/`tool_choice`/`stream` cannot be overridden by user config (written values are ignored with a warning). URL query strings (`?key=`, `?api-version=`) can be carried on `base_url` or a full `endpoint`; request-signing auth (AWS SigV4) is not expressible through passthrough.
- Provider passthrough keys are sent verbatim: typos are not reported by gish (the provider may silently ignore them). Use `--print-request` to inspect the exact request. There is no JSON `null` value, no way to delete an inherited key in a higher config layer, and nested objects replace wholesale across layers.
- The config parser supports only a TOML subset (one-line values: strings, booleans, integers, floats, arrays, inline tables); single-quoted/multiline strings, dates, `nan`/`inf`, dotted keys, and nested sections like `[provider.headers]` are rejected with line-numbered errors.
- Unknown fields returned by a provider (message-level fields such as Doubao `encrypted_content`, or extra fields inside `tool_calls` / `function`) are preserved verbatim in the context JSONL and replayed on later requests, and also appear in `--json` output; gish does not interpret them.
- Usage errors (argument parsing, option conflicts, multiple input sources, `--show-metadata` without JSON) print a single dim `Try 'gish --help' for usage.` hint (no full help); `--init` notices end with `(see \`gish --help\`)`; other errors print only the error message. Full help is printed only for `-h`/`--help`.
- `reasoning_effort`/`max_tokens` are passthrough fields (no gish-side validation); values such as `max_tokens = 0` or unknown effort names are sent verbatim and rejected or ignored by the provider.
- `--print-request` is a provider-level preview only: it does not include pending CLI/stdin input (that is rejected), does not apply repair, and cannot simulate later turns of the agent loop.
- `--dry-run` simulates the first request only (later turns depend on model responses), ignores `[output]` settings, and never writes files (repairs applied in memory, pending input not appended, shell/api_key not persisted); an unset `api_key` is allowed and shown as `Bearer <unset>`.
- Constants such as timeouts/truncation/HTTP timeout (`DEFAULT_TIMEOUT_S=600`, `MAX_TIMEOUT_S=3600`, `OUTPUT_MAX_CHARS=100_000`, provider global request timeout 600s) are code constants, not exposed in config.
- Linux/macOS code paths are implemented, but this repository is tested on Windows (Git Bash + PowerShell 5.1/7+); verify with `cargo test` on those platforms.

## Tool and loop behavior

- With tools disabled (`-nt/--no-tools` or `enable_tools=false`), requests omit `tools`/`tool_choice` and the loop ends after one turn; if the server still returns `tool_calls`, they are warned about and ignored; if the context contains old `tool`/`tool_calls` messages, a startup warning is printed (file untouched; some providers may reject them).
- `max_turns` defaults to `0` (unlimited); reaching a positive limit stops requesting, prints the first 500 chars of the last tool result plus a warning on stderr, and exits 3; JSON mode outputs collected messages/usage without appending a final assistant text message.
- Each shell command runs in a fresh process: cwd inherits gish's cwd (`cd` not persisted), env vars inherit, stdin points to the null device; a non-zero exit code is a normal result for the model, and only argument validation (e.g. out-of-range `timeout_s`) or spawn failure yields an error tool result.
- Shell output above 100,000 characters is middle-truncated by characters (first/last 50,000), with the full output saved to a system temp file (path attached to the tool result); temp files are not cleaned up automatically.
- Tool execution failures (non-zero exit, invalid arguments, spawn failure) are model-visible tool results (faint gray on stdout; error text `gish: ...` + `[exit: -1]`), not gish stderr diagnostics.
- If the model modifies the system message through shell during a run, gish only warns on stderr at the end; the next run uses the modified system.

## Context JSONL and repair

- Line 1 must be a valid `role:"system"` message; missing/invalid/non-system first line exits 1 without modifying the file; a missing context file without `--init` exits 2.
- Non-first `system` lines are ignored with a warning (line kept); blank lines ignored; unknown `role` is not repaired and is sent to the API as-is (API rejection exits 4).
- By default (both `[repair]` switches true), loading automatically deletes malformed JSON lines after line 1, orphan `tool` messages, and unpaired `tool_call`s (partial matches keep matched pairs; assistants left without `tool_calls` stay as plain text if they have text, otherwise are dropped), writes atomically back, and warns per line on stderr; untouched lines keep their text.
- Disabling a repair switch makes load fail with exit 1 (with line numbers and `repair.<name> is false`), no file changes, no API request.
- For manual edits, delete `assistant(tool_calls)` + matching `tool` pairs; deleting one half is repaired (or errors when repair is off). Empirically DeepSeek currently accepts history missing `reasoning_content`, but gish always saves and replays it.
- `reasoning_content` must be replayed in full for thinking-mode requests with tools, otherwise DeepSeek may return HTTP 400.
- Appending uses append + sync; a missing trailing newline is added first.

## CLI / input / config notes

- A positional arg or `--input` value that is an existing file path is read in full; otherwise it is literal text. To send literal text that happens to match an existing filename, use piped stdin or append a JSONL line manually.
- A run accepts only one input source (`--input`, positional args, piped stdin); providing multiple exits 2; empty stdin does not count.
- With no input: if the last line is `user`, run; otherwise print a no-pending-input notice to stderr and exit 0 (no `api_key` required; JSON outputs `{"messages":[]}`, with metadata `usage:null`).
- Missing `api_key` exits 2 without network requests; the new-input path checks before appending the user message, while the pending-input path loads (and may repair via `[repair]`) before checking.
- Options may appear before/after messages; use `--` before a message starting with `-`; `-nt` is mapped to `--no-tools`.
- Action option conflicts (exit 2, no files created/modified): `--init` cannot combine with `--input`/`--json`/`--version`/`--obfuscate-key`/`--show-*`/`--no-tools`; `--obfuscate-key` cannot combine with `--init`/`--version`/`--input`/`--json`/`--show-*`/`--no-tools`/positional args; `--json` cannot combine with `--init`/`--version`/`--obfuscate-key`. `--print-request` cannot combine with `--init`/`--version`/`--obfuscate-key`/`--json`/`--show-*`/`--input`/positional args (it is read-only and never sends requests or writes files).
- `--init`: existing context exits 2; existing config template is kept with a warning (exit 0); system prompt comes from positional args (existing file read in full, otherwise literal text, multiple args joined by spaces) or stdin (empty stdin ignored), both together exit 2; neither uses the default prompt.
- Writing back shell path / obfuscated `api_key` replaces only its line and preserves other content/comments; write-back failure only warns on stderr and continues (explicit `--obfuscate-key` write failure exits 1). Without a config file source, the shell path is not written back.
- Unknown config keys in `[runtime]`/`[output]`/`[repair]` and unknown sections or invalid values exit 2 (unknown `[provider]` keys are valid passthrough); `--config` file must exist and be valid; without `-f`, layers are built-in defaults → user config → nearest project `gish.toml` (up to git root); legacy `.gish.toml` is no longer recognized.
- `[output] metadata` or `--show-metadata` with plain-text output errors with exit 2; JSON errors still go only to stderr; JSON stdout is never colored.
- `--show-tools call_only` prints raw arguments when tool argument parsing fails (cyan, classified as tool call content).
- `--obfuscate-key` ignores `[runtime] obfuscate_api_key = false` (explicit action); already obfuscated keys are validated locally and left unchanged.
- The config template has only the required `[provider]` fields (`api_key`, `base_url`, `model`), active and empty; provider-specific optional fields live in `templates/providers/`. If `--init` shell detection fails, the template shell value is an empty string.
- For notice semantics and color levels of context repair / config write-back / no-pending-input, see `cli.md`.
