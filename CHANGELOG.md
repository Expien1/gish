# Changelog

## [0.3.0] - 2027-01-02

### Added

- **JSONL output**: `--format jsonl` (or `[output] format = "jsonl"`) prints the same
  filtered model-generated message set as `--format json`, one compact JSON object
  per line, with no wrapper and no `usage` (`--metadata-output` is rejected, like
  plain text). The user message is input and is never printed. `tools = "off"` drops
  assistant `tool_calls` objects together with their `tool` responses (pairing
  preserved); `tools = "call_only"` keeps its original meaning (calls without
  responses, not guaranteed to be a valid standalone context); `tools = "all"` keeps
  both; with `thinking` off, `reasoning_content` is stripped and an assistant object
  left empty (no tool_calls, empty/null content, no provider extra fields) is
  omitted entirely (`tool` objects are never dropped). `--thinking-output` with
  `--tool-output all` prints lines byte-identical to the model-generated lines
  appended to the context file. Structured output conflicts with `--stream`, never
  colors stdout, and leaves stdout empty on errors and on no pending input. Output
  format only selects stdout serialization; context write-back is unaffected.
- **Context write control**: `[runtime] save_context = true` (default) and
  `--save` / `--no-save` tri-state CLI overrides. With saving disabled the run
  loads the context file once into memory and never writes it: user input,
  assistant/tool appends, and `[repair]` fixes all stay in memory. Config-side
  write-backs (api_key obfuscation, shell path) still happen. Edits the model
  makes to the context file through shell during such a run are not seen by
  later turns. Previews ignore the flags (they never write); `--init` and
  `--obfuscate-key` conflict with them.
- **Tool result truncation threshold**: `[runtime] max_tool_result_chars`
  (default `20000`; `0` disables truncation). The model-visible shell result is
  middle-truncated to the configured number of characters (equal halves); the
  full output is still saved to a temp file whose path is appended to the tool
  result.
- **Generated help layout**: `gish --help` is rendered from an internal option
  table in Unix two-column style, wraps to `COLUMNS` (default 80), and shows
  long-only paired switches as `--[no-]x`.
- **Contributor guidelines**: `AGENTS.md` documents the project's development
  principles (small reviewable steps, English docs during development, testing
  and formatting expectations).

### Changed

- **Default `max_turns` is now 1024** (was `0` = unlimited), bounding runaway
  loops and request floods; set `max_turns = 0` to keep unlimited turns.
- **Documentation**: English docs updated for JSONL output, `save_context` /
  `--save` / `--no-save`, configurable tool-result truncation, and the new
  `--help` layout; Chinese docs fully resynchronized with the English docs.

**Full changelog**: https://github.com/Expien1/gish/compare/v0.2.0...v0.3.0
