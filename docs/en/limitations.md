# Known Boundaries and Caveats

Known boundaries, caveats, and notes. This document lists **limitations only**; behavior contracts live in the topic documents indexed in [README](../../README.md#documentation-index): [cli.md](cli.md), [config.md](config.md), [context.md](context.md), [shell.md](shell.md), [json.md](json.md).

## Interruption (Ctrl+C / SIGINT)

gish installs **no signal handlers** (no `ctrlc`/`libc` dependency, no cleanup hooks), so Ctrl+C terminates the process immediately with the OS default action. Exit status is the shell's usual signal exit (Unix 130 = 128+SIGINT; Windows `STATUS_CONTROL_C_EXIT` / 0xC000013A); gish prints no cancellation message of its own.

- **No half message is persisted**: the assistant message is appended only after a complete response; on Ctrl+C during a request (streaming or not) the current turn is not written. Previously completed turns and the user input already appended (for `--input`/positional/stdin runs) stay on disk. Re-running `gish` with no input continues from that pending user message; passing the same input again appends a duplicate user message.
- **Non-streaming**: while waiting for the response nothing of the current turn has been printed yet (earlier turns' `--tool-output`/`--thinking-output` output stays). A context line whose append was interrupted mid-write can be left malformed; the default `[repair] invalid_lines = true` removes it on the next load (turn repair off to make it an error instead). Atomic rewrite paths (context repair, config write-back) use temp file + rename, so an interruption can leave a `.tmp` file behind but never a half-written file.
- **Streaming**: text/reasoning deltas already printed to stdout stay there (no trailing newline is added); the stream is not finalized and no assistant message is appended. If Ctrl+C hits while reasoning is being printed with colors, the DIM ANSI sequence is never reset, so the terminal may stay dim until another command resets it (`reset`).
- **During a shell tool call (Unix)**: each command runs in its own process group (`process_group(0)`) so timeouts can kill the whole tree. Terminal Ctrl+C only reaches gish's process group, so **the child command keeps running in the background** (e.g. `sleep 300` survives; a server keeps holding its port). On Windows children share the console and normally also receive Ctrl+C, though grandchildren are not guaranteed.
- No sandbox/rollback: shell side effects already performed in earlier turns are not undone by an interruption.

## Security and trust boundaries

- The model can run arbitrary shell commands, including modifying the context file itself; the system-hash check only warns on stderr at the end of a run—it does not block or restore, and there is no sandbox or approval flow.
- The full context history is sent to the configured API; do not put sensitive data in it.
- The API key lives in `gish.toml`: restrict file permissions and add it to `.gitignore`; environment variables such as `DEEPSEEK_API_KEY` are not read.
- `api_key` obfuscation is **not encryption** (see [config.md](config.md#api_key-obfuscation) for format/recovery): anyone who can read `machine_id` on the same machine can recover it; after moving machines or reinstalling, decryption fails and you must re-enter the plaintext key. Setting `[runtime] obfuscate_api_key = false` only disables automatic write-back and cannot decrypt existing ciphertext.
- Unsigned/unnotarized Windows/macOS release binaries may be blocked by the OS (see [publishing.md](publishing.md)).

## Feature boundaries (not supported)

- **Streaming** is plain-text only; JSON/JSONL output is buffered and rejected with streaming. Tool-call arguments are buffered until the stream ends and only the first tool call runs; streaming requests no `stream_options`/usage, so usage aggregation is unavailable in streaming mode. Vendor SSE differences (`[DONE]` may be missing, comment keep-alives, unknown delta fields merged heuristically—strings concatenated, arrays extended, objects shallow-merged, other values last-wins, `Content-Type` JSON fallback) are handled defensively but not verified against every provider. An interrupted stream may leave partial text on stdout while exiting 1 and never appends a partial assistant message; intermediate `content` on a tool-call turn is printed as it arrives in streaming mode (suppressed in non-streaming mode).
- **No parallel tool calls**: when the model returns multiple `tool_calls`, only the first runs, the rest are ignored with a stderr warning.
- **No automatic context compaction**: long sessions require manual JSONL editing or shortening history; `max_turns` is only an optional turn cap.
- **No multi-provider abstraction / protocol translation**: only the OpenAI Chat Completions wire shape is supported (no Anthropic Messages / Gemini native / Responses API). Provider-specific body fields are handled by `[provider]` passthrough and extra `headers`; only DeepSeek is tested—verify endpoint paths, model names, and thinking switches per provider using `templates/providers/` (each file links official docs and a verified date; templates are documentation, not code, and can go stale).
- **No request-signing auth**: URL query strings (`?key=`, `?api-version=`) can be carried on `base_url` or a full `endpoint`, but signing schemes (AWS SigV4) cannot be expressed through passthrough. `Authorization`/`Content-Type` headers and the `messages`/`tools`/`tool_choice`/`stream` body keys cannot be overridden by user config.
- **Config limits**: passthrough keys are sent verbatim (typos are silently accepted by gish; the provider may ignore them); there is no JSON `null`, no way to delete an inherited key in a higher config layer, and nested objects replace wholesale across layers; the parser supports only a one-line TOML subset (no single-quoted/multiline strings, dates, `nan`/`inf`, dotted keys, nested sections, duplicate keys). `base_url`/`model` have no built-in vendor defaults. Use `--print-request`/`--dry-run` to inspect requests.
- **Previews are first-turn only**: `--print-request` (current context, no input) and `--dry-run` (first request including input, no writes/no network) cannot simulate later turns; `--dry-run` ignores `[output]` settings.
- **No session database/recovery, no TUI, no cost/budget control** (compute from JSON usage externally), **no automatic AGENTS.md/SYSTEM.md loading**, **no built-in extension mechanism**.
- **No sandbox/permission approval; no recursion depth or token budget**: models can recursively invoke gish through shell, adding requests and cost per level; scope sub-tasks in prompts.
- **No concurrency lock**: concurrent runs on the same context file have no file lock and results are not guaranteed; multiple agents must use separate context files and working directories.
- **Temp files not cleaned**: full shell output above the truncation limit is written to a system temp file whose path is returned to the model; gish never deletes these files.
- **Constants are code constants**: `DEFAULT_TIMEOUT_S=600`, `MAX_TIMEOUT_S=3600`, `OUTPUT_MAX_CHARS=100_000`, provider global HTTP timeout 600s, tool schema.
- **Platform coverage**: Linux/macOS code paths are implemented, but this repository is tested on Windows (Git Bash + PowerShell 5.1/7+); verify with `cargo test` on other platforms.
