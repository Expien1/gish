# Context JSONL Specification

The context JSONL is gish's only persistent state; the default filename is `gish.jsonl` (`-c/--context` changes it). Requirements in [SPEC.md: Context JSONL Specification](./SPEC.md#4-context-jsonl-specification) and [System Integrity Check](./SPEC.md#11-system-integrity-check).

## File structure

- Line 1 must be a JSON object with `role: "system"`; `gish --init` writes a minimal template and users may edit it freely.
- Lines 2..N append `user` / `assistant` / `tool` messages in chronological order; gish sends them verbatim as `messages` in file order.
- A `system` message outside line 1 is ignored on load with stderr warning: `gish: system message at line N ignored; system must be first line`.
- Invalid JSON lines after line 1 are deleted and atomically written back, with line numbers and reasons reported on stderr; a missing, invalid, or non-system first line is an error (exit 1, file untouched).
- Blank lines are ignored.

## Message fields

| role | Required fields | Notes |
|---|---|---|
| `system` | `content` | Only allowed on line 1 |
| `user` | `content` | External input is wrapped and appended by gish |
| `assistant` (text) | `content`, optional `reasoning_content` | Must save `reasoning_content` when the model returns it |
| `assistant` (tool call) | `content: null`, `tool_calls`, optional `reasoning_content` | Each `tool_calls` entry has `id`, `type`, `function.name`, `function.arguments` (JSON string) |
| `tool` | `tool_call_id`, `content` | `content` is the merged shell output + status line |

Unknown fields returned by the provider (for example Doubao `encrypted_content` at message level, or extra fields inside `tool_calls` entries / `function` objects) are preserved verbatim in the JSONL line and replayed on every later request; gish never interprets or repairs them. They also appear in structured output (`--format json`/`jsonl`) for the producing run.

`reasoning_content` must be replayed completely in thinking-mode requests with `tools` (otherwise DeepSeek returns HTTP 400); when absent it is omitted on serialization, while `content` is always present (`null` for tool-call messages). Empirically today's DeepSeek accepts history missing `reasoning_content`, but gish always saves and replays it anyway (required by spec, guards against provider policy changes).

## Appending and initialization

- `--init` uses `create_new` (default `gish.jsonl`) and errors with exit 2 if the file exists; never overwrites.
- The default system line is the built-in minimal prompt; `gish --init` can take the system prompt from positional args (text or existing file contents) or piped stdin (leading UTF-8 BOM stripped), using the same rules as runtime input; see [cli.md](cli.md).
- Appending adds a trailing newline if the file lacks one, writes a compact JSON line, then `sync_all`.
- The tool schema is hard-coded in [tools.rs](../../src/tools.rs) and never stored in JSONL; editing the context cannot widen the model's capabilities.

## Write-back

By default every run writes: the input user message, generated assistant/tool messages, and `[repair]` fixes (when triggered). `[runtime] save_context = false` (CLI `--no-save`) is for a temporary round that should not be remembered: the file is read once as a snapshot, repaired in memory, and never written, so the next run starts from the unchanged file (config-side write-backs such as api_key obfuscation and the shell path are unaffected). In-memory mode does not re-read the file between turns, so shell edits to the context file during the run are invisible to later turns. Output format never changes write-back behavior.

## Context auto-repair (delete first)

On load (at run start and on every loop reload), gish by default deletes only **definitely unusable** content and atomically writes back the repaired file (untouched lines keep their original text and formatting), reporting each deletion on stderr. Problems not fixable by deletion fail directly; no speculative deletions.

| Case | Handling | Warning/result example |
|---|---|---|
| Missing/invalid JSON first line, or first line not `system` | **Error and exit**, file untouched | `line 1: first line must be a system message...` |
| Invalid JSON / unparseable message line after line 1 | Delete line and write back | `line 4: removed invalid JSON line (...)` |
| `tool` message without a preceding assistant `tool_calls` containing its `tool_call_id` | Delete that `tool` line | `line 3: dropped orphan tool message (tool_call_id \`call_x\`)` |
| Assistant `tool_call` without a matching `tool` response | Delete that `tool_call`; if the assistant then has no `tool_calls`: keep as plain-text assistant if `content` is non-empty, otherwise delete the assistant line | `line 3: dropped tool_call \`call_x\` (no matching tool message)` / `line 3: dropped assistant tool-call message (no matching tool responses)` |
| Assistant has multiple `tool_calls`, only some matched | Keep matched calls and `tool` messages, delete the rest and orphan `tool`s | same as above |
| `system` message outside line 1 | Keep ignoring the line with a warning (not sent, not removed) | `system message at line N ignored; system must be first line` (stderr prefixed `gish: `) |
| **Unknown `role`** or other semantics whose API acceptance is uncertain | **Do not repair/delete**; send as-is and let the API decide (error exits 4) | provider error written to stderr |
| Complete pairs / normal lines | File untouched (original text/format preserved) | none |

**Repair switches** (`[repair]`, default both `true`): with `invalid_lines = false`, malformed lines after line 1 are not deleted but reported with line numbers and exit 1; with `tool_pairing = false`, any pairing problem is not deleted but all offending lines are listed and exit 1. Neither modifies files nor sends requests. Ignoring non-first `system` lines is not covered by these switches.

For manual editing, delete entire failed `assistant(tool_calls)` + `tool` message groups and continue; deleting only one half is fixed by `[repair]` (or errors with exit 1 when repair is off). Repair is idempotent: reloading a repaired file produces no new warnings. Blank lines are ignored (not written back).

## System hash check

At run start gish records the FNV-1a 64-bit hash of the canonical JSON of line 1, then reloads and compares at run end. If modified during the run (e.g. the model edits the JSONL through shell), stderr prints:

```text
gish: system message was modified during this run; review the context file
```

Nothing is restored or blocked; the next run loads the modified system. This is a visibility mechanism, not a sandbox.
