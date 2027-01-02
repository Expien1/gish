# Changelog

Only the latest release's notes are kept here to avoid unbounded growth; older
notes live in the git history and on the GitHub Releases page. Before tagging
`vX.Y.Z`, replace this file with the `## [X.Y.Z]` section for that release; the
release workflow extracts the section matching the tag and fails if it is missing.

## [Unreleased]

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
- **Default `max_turns` is now 1024** (was `0` = unlimited), bounding runaway
  loops and request floods; set `max_turns = 0` to keep unlimited turns.

## [0.2.0] - 2027-01-01

### Added

- **Configuration-only provider adaptation**: any unrecognized `[provider]` key is
  passed through verbatim to the top level of the request body (e.g. `thinking`,
  `enable_thinking`, `reasoning_effort`, `max_tokens`, `temperature`); `headers`
  adds extra HTTP headers (`Authorization`/`Content-Type` stay gish-managed);
  `endpoint` overrides the full chat-completions URL and `base_url` query strings
  are preserved (`…/v1?api-version=1` → `…/v1/chat/completions?api-version=1`).
- **Vendor templates**: `templates/providers/` with 12 fragments (DeepSeek, Qwen
  via Bailian, Kimi, GLM, Doubao via Ark, MiniMax, SiliconFlow, Qianfan, Hunyuan
  via TokenHub, Spark, StepFun, OpenAI), each with its official docs link and a
  verified date; usable with `gish -f templates/providers/<vendor>.toml`.
- **Preview modes**: `--print-request` (current context, read-only) and
  `--dry-run` (first request including this run's input; repairs applied in memory
  only; no writes, no network). Both share the real request builder and reflect
  `[output] stream`.
- **Streaming output**: `[output] stream = true` and `-s/--stream` (or
  `--no-stream`) stream plain-text output incrementally over SSE (with
  `--thinking-output`, reasoning deltas stream dim before content); JSON
  responses fall back to normal parsing; tool arguments are buffered until the
  stream ends; interrupted streams exit 1 without appending a partial message.
- **Lossless provider fields**: unknown fields on messages and inside
  `tool_calls`/`function` (e.g. Doubao `encrypted_content`) are preserved verbatim
  in JSONL and replayed on later requests via `#[serde(flatten)] extra`.
- **CLI**: output/tool options are tri-state overrides and cover both
  directions: `--format <text|json>` (replaces `-j/--json`),
  `--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`,
  `--metadata-output`/`--no-metadata-output`, `--tool-output <off|call_only|all>`
  (replaces `--show-tools`), `--tools`/`-nt, --no-tools`; conflicting positive/
  negative pairs are usage errors; help regrouped into Conversation / Setup /
  Output / Preview / Info; tool results use a faint gray distinct from dim
  reasoning.
- **Docs**: `docs/en/guide.md` rewritten as a complete single-document tutorial;
  topic docs, SPEC, architecture, design notes, testing, and limitations updated;
  Ctrl+C / interruption behavior documented.

### Changed

- `reasoning_effort` and `max_tokens` are now ordinary passthrough keys instead of
  typed, validated fields (values are sent verbatim).
- Config layering is documented per key: empty strings mean "unset" and keep the
  lower-layer value; `false` and `max_turns = 0` are real overrides; `headers`
  merge per name and passthrough keys replace whole values (shallow); there is no
  deletion syntax.
- Usage errors and `--init` notices no longer print the full help; they print a
  single dim hint (`Try 'gish --help' for usage.`; `--init` notices end with `(see gish --help)`).
  Full help is printed only for `-h/--help`.
- Internals restructured: `config/` split into submodules, `main` split into
  `cli`/`input`/`output`, shell tool schema moved to `tools.rs`, output logic
  moved to a `RunOutput` sink, SSE parsing in pure `provider/sse.rs`, shared
  `tests/common` helpers.

### Breaking changes

- `base_url` and `model` no longer have built-in DeepSeek defaults: `base_url`
  (unless `endpoint` is set) and `model` are required and missing/empty values
  exit 2 before any request (`base_url not set in config` /
  `model not set in config`). Configs that relied on the old defaults must set
  them explicitly.
- The `--init` config template changed: `[provider]` contains only the three
  active empty required fields (`api_key`, `base_url`, `model`); optional
  provider fields come from `templates/providers/` instead of commented examples.
- Help behavior changed as described above (no automatic full help).
- CLI output/tool flag names changed: `-j`/`--json` → `--format <text|json>`,
  `--show-thinking` → `--thinking-output` / `--no-thinking-output`,
  `--show-metadata` → `--metadata-output` / `--no-metadata-output`,
  `--show-tools <mode>` → `--tool-output <mode>`; `--tools` was added as the
  positive counterpart of `--no-tools`. Old names are removed (no aliases).
- CLI flags now override config booleans in both directions (previously they
  could only turn options on/off one-way: `--stream`, `--show-thinking`,
  `--show-metadata` were OR-ed, `--no-tools` only forced false).

**Full changelog**: https://github.com/Expien1/gish/compare/v0.1.0...v0.2.0
