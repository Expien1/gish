<p align="center">
  <img src="docs/img/gish.svg" alt="gish logo" width="120">
</p>

<h1 align="center">gish</h1>

<p align="center"><a href="docs/zh/README.md">简体中文</a> | English</p>

gish is a Unix-philosophy LLM agent you can pipe: a one-shot command-line tool that reads a JSONL conversation file, calls an OpenAI-compatible model, lets it run shell commands, appends the results back to the same file, prints the answer, and exits.

Think of an LLM as a text filter—text in, text out—that happens to be able to run a shell command. The session is not hidden in a database or a long-running process: it is one plain JSONL file whose lines are exactly the `messages` sent to the API. That means you can edit the conversation by hand, diff it, branch it with git, feed it from a script, or compose it with any other command-line tool. Interactive TUI agents are great for conversation—gish itself was developed with one ([pi](https://github.com/earendil-works/pi))—but they are awkward to script. gish explores the other end of the design space: small, explicit, disposable, and easy to automate.

There is one tool (`shell`), one persistent file, and one request per turn. Provider differences are configuration, not code: any OpenAI Chat Completions-compatible endpoint works by setting `[provider]` fields, with ready-made fragments for 12 providers in [`templates/providers/`](templates/providers/).

## Quick start

```sh
cargo install gish-agent      # or download a binary from GitHub Releases
gish --init "Your system prompt"   # creates gish.jsonl and gish.toml
# fill [provider] api_key / base_url / model, or copy a fragment from templates/providers/
gish --print-request          # inspect the exact request; no network, no writes
gish "list the .rs files in src and count their lines"
gish -s "explain this error"  # stream plain-text output; add --thinking-output for reasoning
echo "explain this project" | gish   # pipe input via stdin
gish -c other.jsonl "continue"       # one context file = one session / one agent
```

A short demo transcript:

```text
$ gish -c demo.jsonl "how many .rs files are in src? run find if helpful" --tool-output call_only
$ find src -name '*.rs' | wc -l
      20
[exit: 0, 0.1s]
There are 20 Rust source files in src/.
$ gish -c demo.jsonl "which one defines the SSE parser?"
src/provider/sse.rs defines the SSE parser.
```

`gish --help` prints all options grouped by user intent (Conversation, Setup, Output, Preview, Info). For the full walkthrough see [docs/en/guide.md](docs/en/guide.md); for version changes see [CHANGELOG.md](CHANGELOG.md).

## Highlights

- **One-shot CLI, not a daemon.** Run it, get text, exit. stdout carries only what you asked for; diagnostics go to stderr, so pipes and `$(...)` just work.
- **The session is an editable JSONL file.** One line per message, no hidden state. Edit, repair, diff, version, or delete it like any other text file.
- **One tool: `shell`.** The model can read, write, run commands, and build its own workflows. The tool schema is hard-coded; editing context cannot widen it.
- **Any OpenAI-compatible provider by configuration.** Flat `[provider]` passthrough (`thinking`, `enable_thinking`, `reasoning_effort`, `max_tokens`, `temperature`, …), extra `headers`, an `endpoint` override, and 12 vendor fragments with official docs links in `templates/providers/`.
- **Preview before you spend tokens.** `--print-request` shows the request for the current context; `--dry-run` simulates the first request including this run's input. Neither writes files or touches the network.
- **Streaming plain-text output.** `-s/--stream` (or `--no-stream`) prints text (and, with `--thinking-output`, reasoning) as SSE deltas arrive; JSON output stays a single object and JSONL stays line-delimited.
- **Lossless provider fields.** Unknown fields on messages or inside tool calls (for example Doubao's `encrypted_content`) are preserved verbatim in JSONL and replayed on later turns.
- **Composable by design.** One context file per agent; combine with git, shell scripts, pipes, cron, or other agents. gish can recursively invoke gish.
- **Small footprint.** Single binary, synchronous HTTP (`ureq`), no async runtime, a short dependency list.

## Installation

- crates.io: `cargo install gish-agent` (package name `gish-agent`, installed binary `gish`).
- GitHub Releases: download the archive for Linux x86_64, macOS x86_64/arm64, or Windows x86_64, extract it, and put `gish` (`gish.exe` on Windows) on `PATH`.
- From source: `cargo build --release` → `target/release/gish` (or `target\release\gish.exe`).

See [docs/en/publishing.md](docs/en/publishing.md) for the release process and packaging.

## Usage examples

### Configuration and API key

Configuration lives in `gish.toml` (`gish --init` creates a template with active empty required `[provider]` fields and explicit defaults for the other tables):

```toml
[provider]                    # model / endpoint / key — all required; no vendor defaults
api_key = "sk-..."            # required; may hold gish-enc:... after first-run obfuscation
base_url = "https://api.deepseek.com"   # required unless endpoint is set
model = "deepseek-flash"      # required
# endpoint = "https://host/v1/chat/completions"   # optional full URL override (wins over base_url)
# headers = { "X-Custom" = "value" }              # optional extra HTTP headers
# Any other [provider] key is passed through into the request body as-is, e.g.
# thinking = { type = "enabled", clear_thinking = false }
# reasoning_effort = "high"
# max_tokens = 4096

[runtime]
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"  # auto-detected if omitted
max_turns = 0                 # 0 = unlimited (default), positive = hard limit
obfuscate_api_key = true      # obfuscate a plaintext api_key and write it back on first run
enable_tools = true           # false = pure text chat (no shell tool)
save_context = true           # false = do not write this run's messages or repairs to the context file

[output]
format = "text"               # text | json | jsonl
metadata = false              # JSON only: include aggregate usage
tools = "off"                 # off | call_only | all
thinking = false              # include reasoning_content
stream = false                # stream plain-text output (not with json/jsonl output)
color = "auto"                # auto | always | never

[repair]                      # context auto-repair switches (default true)
invalid_lines = true          # delete malformed JSON lines after line 1 and write back
tool_pairing = true           # drop unpaired tool / tool_calls messages and write back
```

- **CLI overrides:** every output/tool flag is tri-state and overrides config in both directions: `--format <text|json|jsonl>`, `--stream`/`--no-stream`, `--thinking-output`/`--no-thinking-output`, `--metadata-output`/`--no-metadata-output`, `--tool-output <off|call_only|all>`, `--tools`/`--no-tools`, `--save`/`--no-save`, `--color <mode>`; contradictory pairs (e.g. `--stream --no-stream`) are usage errors.
- **Layering:** built-in defaults (runtime/output/repair only; no vendor defaults for `base_url`/`model`) → user config (`$XDG_CONFIG_HOME/gish/config.toml` or `~/.config/gish/config.toml`) → nearest project `gish.toml` (walking up to the git root). Each key inherits and overrides independently; an empty string means "unset" and keeps the lower value; `false` and `max_turns = 0` are real overrides; `headers` merge per name and passthrough keys replace whole values (shallow); there is no delete syntax. `-f/--config <path>` uses only built-in defaults + that file.
- **API key:** read only from config—no environment variables, no `--api-key`, never written to stdout/JSONL/logs. A plaintext key is obfuscated on first run with the machine id plus a timestamp and written back to the file that supplied it; `gish --obfuscate-key` does it on demand. It is obfuscation, not encryption: moving to another machine requires re-entering the plaintext key.
- **Defaults:** `[runtime]`, `[output]`, `[repair]` defaults are listed explicitly by `gish --init`; `base_url` (unless `endpoint` is set) and `model` are required and missing values exit 2 before any request.
- Full field reference, parser subset, and write-back rules: [docs/en/config.md](docs/en/config.md).

### Any OpenAI-compatible provider

Vendor-specific switches are not special-cased in gish; they are plain request fields. Put them in `[provider]` and gish passes them through untouched. Start from a fragment in [`templates/providers/`](templates/providers/) (12 vendors: DeepSeek, Qwen via Bailian, Kimi, GLM, Doubao via Ark, MiniMax, SiliconFlow, Qianfan, Hunyuan via TokenHub, Spark, StepFun, OpenAI—each file links its official docs and a verified date).

```toml
# Zhipu GLM (open.bigmodel.cn)
[provider]
api_key = "sk-..."
base_url = "https://open.bigmodel.cn/api/paas/v4"
model = "glm-5.3"
# optional, passed through verbatim:
thinking = { type = "enabled", clear_thinking = false }
reasoning_effort = "high"
max_tokens = 4096
```

```toml
# Alibaba Cloud Bailian / Qwen (compatible mode)
[provider]
api_key = "sk-..."
base_url = "https://dashscope.aliyuncs.com/compatible-mode/v1"
model = "qwen-plus"
enable_thinking = true
```

- `gish --print-request` shows exactly what would be sent, including passthrough fields and the masked `Authorization` header.
- Keys gish manages itself (`messages`, `tools`, `tool_choice`, `stream`, and the `Authorization`/`Content-Type` headers) are ignored with a warning if you write them; gish owns the `shell` tool schema.
- A provider that needs a query string on the base URL keeps it: `https://host/v1?api-version=1` becomes `https://host/v1/chat/completions?api-version=1`; or set the full `endpoint`.
- Responses may contain fields gish doesn't know (for example Doubao's `encrypted_content`); they are preserved in JSONL and replayed on later turns.
- gish is tested against the reference DeepSeek endpoint; check the official docs linked in each vendor template and verify behavior with `--print-request`/`--stream` when switching providers.

### Preview before you send

Both preview commands print `POST <url>`, the headers with secrets masked, and a pretty JSON body to stdout, then exit 0. Neither sends a request.

```sh
gish --print-request                 # current context as-is; first/next request; no repair, no writes
gish --dry-run "hello"               # simulated first request including this input; no writes
```

- `--print-request` shows the request for the current context file, does not accept input, and loads the context with repair disabled (a context needing repair errors). Useful when you edited the JSONL by hand or changed config.
- `--dry-run` accepts normal input (`--input`/positional/stdin), applies `[repair]` in memory only (warnings printed, file untouched), appends the input to the previewed `messages` in memory, and never persists shell or obfuscates the key. With no input and no pending user message it prints the no-pending notice.
- Both allow an unset `api_key` (`Authorization: Bearer <unset>`), and both reflect `[output] stream` in the `stream` field. Only the first turn is shown—later turns depend on the model's replies.

### Context JSONL and auto-repair

The context is a single JSONL file (default `gish.jsonl`); each line is an [OpenAI](https://platform.openai.com/docs/api-reference/chat) native message, and the whole file is the conversation history. It is editable by hand: as long as line 1 is a valid `system` message and the remaining lines are valid messages (or repairable by `[repair]`), it can run. Continuing a conversation means running the same file again (with new input, or after appending a `role: "user"` line).

```json
{"role":"system","content":"You are gish, a terminal assistant. ..."}
{"role":"user","content":"list .rs files"}
{"role":"assistant","content":null,"reasoning_content":"...","tool_calls":[{"id":"call_1","type":"function","function":{"name":"shell","arguments":"{\"command\":\"ls *.rs\"}"}}]}
{"role":"tool","tool_call_id":"call_1","content":"demo.rs\n[exit: 0, 0.2s]"}
{"role":"assistant","content":"There is one demo.rs in the current directory.","reasoning_content":"..."}
```

- Line 1 must be `system`; `system` lines elsewhere are ignored with a warning; blank lines are ignored.
- `reasoning_content` must be saved and replayed verbatim (required by thinking models with tools); unknown provider fields on messages, tool calls, and functions are preserved and replayed too.
- Auto-repair (`[repair]`, both on by default): malformed JSON lines after line 1, orphan `tool` messages, and unpaired `tool_call`s are deleted, written back atomically, and reported one by one on stderr. With the corresponding switch off, gish reports errors with line numbers and does not modify the file.
- If the model edits line 1 through shell during a run, gish warns on stderr at the end; it never blocks or restores. See [docs/en/context.md](docs/en/context.md) for format details and repair rules.
- `--no-save` (or `[runtime] save_context = false`) runs against an in-memory snapshot: the context file is read once and never written (no user/model appends, no repair write-back). Output format never affects write-back.

### Shell tool

The model's only tool is `shell`; its schema is hard-coded in the binary and never stored in the context file:

```toml
[runtime]
# Auto-detected if omitted; on Windows you can also use Git Bash's sh.exe
shell = "C:\\Program Files\\Git\\bin\\sh.exe"
```

- Each call runs in a fresh process: working directory inherits gish's cwd (`cd` is not persisted), environment is inherited, stdin is the null device; stdout and stderr are merged into one stream.
- `timeout_s` (1–3600 seconds, default 600) kills the whole process tree on timeout (Unix process group; Windows `taskkill /T /F`); a non-zero exit code is a normal result for the model to interpret.
- Output above 100,000 characters is middle-truncated; the full output is saved to a temp file whose path is appended to the result.
- Auto-detection: Unix `$SHELL` → `bash`; Windows `pwsh` → `powershell` → system PowerShell; the absolute path is written back to the config (when a config file exists), and the tool description tells the model `Current shell: <path> (<type>).`.
- With tools disabled (`-nt/--no-tools` or `enable_tools = false`), requests omit `tools`; returned `tool_calls` are warned about and ignored so the reply is plain text. `--tools` overrides a config `enable_tools = false` for one run. See [docs/en/shell.md](docs/en/shell.md) for the full contract.

### Output: plain text, streaming, JSON, colors

```sh
gish --thinking-output "task"               # include reasoning (dim)
gish --tool-output call_only "task"         # show tool commands (cyan)
gish --tool-output all "task"               # also show model-visible tool results (faint gray)
gish -s --thinking-output "task"            # stream deltas as they arrive
gish --format json --metadata-output "task" # one JSON object at the end, with aggregate usage
gish --format json --metadata-output "task" | jq .usage  # extract usage (jq: https://jqlang.org/)
gish --format jsonl --tool-output all "task" # one JSON object per line (context-style messages)
gish --no-save --format jsonl --tool-output all --thinking-output "task" # dry run with the real model: print the context delta, write nothing
```

- **stdout / stderr:** stdout carries only the requested output; errors, warnings, notices, and repair messages go to stderr (even in JSON/JSONL mode).
- **Streaming (`-s/--stream` or `[output] stream = true`):** plain-text output only; conflicts with structured output (`--format json` or `jsonl`). Text deltas print as they arrive; with `--thinking-output`, reasoning prints dim first and the style resets before content. `--no-stream` turns config streaming off for one run. Tool-call arguments are buffered until the stream ends. If the provider ignores `stream` and replies with JSON, gish falls back to a normal non-streaming reply. An interrupted stream exits 1 and never appends a partial assistant message.
- **JSON mode (`--format json` or `[output] format = "json"`):** prints one JSON object `{"messages":[...],"usage":{...}?}` at the end; `messages` contains only model-generated messages from this run, filtered by `tools`/`thinking`; `--metadata-output` adds aggregate `usage` (JSON output only). JSON is never colored and never streamed.
- **JSONL mode (`--format jsonl` or `[output] format = "jsonl"`):** prints the same filtered model-generated messages, one compact JSON object per line, no wrapper, no `usage` (so `--metadata-output` is rejected). `tools = off` drops tool-call and tool-result objects together; `call_only` keeps its original meaning; assistant objects left empty after reasoning is stripped are omitted. `--thinking-output --tool-output all` emits the original context lines (the user message is input and never printed). Never colored, never streamed.
- **Colors:** `auto` detects TTY/`NO_COLOR`/`TERM=dumb`; `always`/`never` override. Final answer default; reasoning dim; tool results faint gray (darker than dim, so they stay distinguishable); tool commands cyan; warnings yellow; errors red; hints dim; JSON/JSONL stdout never colored.
- **Exit codes:** 0 success (including `--init`, `--version`, `--obfuscate-key`, previews, no pending input), 1 runtime error, 2 config/usage error, 3 positive `max_turns` reached, 4 provider HTTP non-2xx. Usage errors print the error line plus a single dim hint `Try 'gish --help' for usage.`; full help is printed only for `-h/--help`.
- Details: [docs/en/cli.md](docs/en/cli.md) and [docs/en/json.md](docs/en/json.md).

### Recipes

**English to shell.** Since input and output are text, a model can emit the command even without the shell tool:

> [!WARNING]
> This pipes model output straight into a shell with no confirmation or sandbox. Model hallucinations or prompt injection could execute dangerous commands. Only use it when you trust the model output; consider removing `| sh` first and reviewing the output manually.

```sh
gish --init "Only output Bash commands, no prose or code fences"
gish -nt "count the lines of .rs code in this project excluding comments" | sh
```

Wrap it in a shell function and you have a natural-language shell:

```sh
ask() { gish -c "$HOME/.cache/gish/ask.jsonl" "$*"; }   # a tiny reusable assistant
```

**Git-branched conversations.** One context file is one branch; `git checkout` switches the model's memory:

```sh
gish -c plan.jsonl "design feature X"
cp plan.jsonl plan-b.jsonl && gish -c plan-b.jsonl "try the simpler design"
git add plan*.jsonl && git commit -m "snapshot agent contexts"
```

**Two agents reviewing each other.** Pipe one agent's output into another with its own context file:

```sh
draft=$(gish -c writer.jsonl "draft a release note for the latest commits")
gish -c reviewer.jsonl "review this draft and list concrete issues: $draft"
```

**Sub-agents.** The model can invoke gish through the shell tool to dispatch subtasks. Give every sub-agent its own context file and working directory:

```sh
gish -c main.jsonl "use gish -c research.jsonl to investigate, then summarize the findings"
```

**Recipes from ordinary Unix tools.** Feed a git diff to a commit-message author, or summarize a directory from cron:

```sh
git diff --cached | gish -c commitmsg.jsonl "write a conventional commit message"
gish -c daily.jsonl "summarize the files changed in this repo today: $(git log --since=midnight --name-only --pretty=format: | sort -u)"
```

**Traceable streaming log.** Keep reasoning and the answer in one streamed file while still printing normally:

```sh
gish -s --thinking-output "explain this stack trace: $(cat error.log)" | tee run.log
```

**Debugging a request.** Before blaming the model, check what was actually sent:

```sh
gish --print-request -c ctx.jsonl
gish --dry-run "are the passthrough fields right?" --color never
```

## How it works

At its core, gish resolves configuration and input, sends a Chat Completions request (non-streaming or SSE-streaming) to an OpenAI-compatible endpoint, lets the model call the single `shell` tool if it asks, appends each message to the JSONL file, and prints the requested output. Request construction (`build_request_body` + `prepare`) is pure and shared by the real send path and both preview commands, so `--print-request`/`--dry-run` cannot drift from what is sent.

For details, see the documentation in [docs/en/architecture.md](docs/en/architecture.md), [docs/en/context.md](docs/en/context.md), and [docs/en/SPEC.md](docs/en/SPEC.md). The git history and [CHANGELOG.md](CHANGELOG.md) track changes; most code and docs were developed by conversing with AI from a requirements document, with human design input and review.

## Known boundaries and caveats

- The model can run arbitrary shell commands, including modifying the context file's `system` message; the system-hash check only warns on stderr at the end of a run. There is no sandbox, approval flow, or recursion limit.
- The full context history is sent to the configured API; do not put sensitive data in it. `gish.toml` contains your key—keep it out of git and restrict its permissions.
- `api_key` obfuscation is not encryption: it is recoverable on the same machine, and moving machines/reinstalling means re-entering the plaintext key.
- Only the OpenAI Chat Completions wire shape is supported (no Anthropic Messages / Gemini native / Responses API). Vendor differences are handled by configuration passthrough and headers; only DeepSeek is tested—verify other providers against their docs and `templates/providers/`.
- Streaming is plain-text only and JSON/JSONL are never streamed; there are no parallel tool calls (only the first `tool_calls` entry runs), no automatic context compaction, no session database, and no TUI.
- Ctrl+C has no custom handling: the process dies with the OS signal exit; on Unix a running shell command keeps running in its own process group; an interrupted stream may leave partial text on stdout (but never a partial context message). See [docs/en/limitations.md](docs/en/limitations.md) for the full list.

## Documentation index

| Document | Contents |
|---|---|
| [docs/en/guide.md](docs/en/guide.md) | Complete tutorial: every option, preview modes, config/context/shell, output, multi-agent |
| [docs/en/cli.md](docs/en/cli.md) | CLI options, conflicts, input, colors, exit codes, error messages |
| [docs/en/config.md](docs/en/config.md) | Config sources/layering, four tables, passthrough/headers/endpoint, template, `api_key` obfuscation |
| [docs/en/context.md](docs/en/context.md) | Context JSONL format, repair rules, system hash |
| [docs/en/shell.md](docs/en/shell.md) | Shell tool contract, timeouts, truncation, shell resolution, PowerShell 5.1 layer |
| [docs/en/json.md](docs/en/json.md) | JSON/JSONL output structures, filter rules, aggregate usage |
| [docs/en/architecture.md](docs/en/architecture.md) | Module responsibilities, dependency direction, data flow |
| [docs/en/limitations.md](docs/en/limitations.md) | Interruption, security, feature boundaries, platform caveats |
| [docs/en/testing.md](docs/en/testing.md) | Test layers, coverage, check commands |
| [docs/en/design-notes.md](docs/en/design-notes.md) | Design references and tradeoff rationale |
| [docs/en/publishing.md](docs/en/publishing.md) | crates.io / GitHub Releases publishing and CI guide |
| [docs/en/SPEC.md](docs/en/SPEC.md) | Requirements and design constraints |
| [CHANGELOG.md](CHANGELOG.md) | Latest release notes (older notes in git history and Releases) |
| [templates/providers/](templates/providers/) | Ready-to-copy provider fragments with official docs links |

## Q&A

### Why the name gish?

It comes from a combination of the first few letters of "Ghost In the SHell". I had just watched *Ghost in the Shell(2026 version)* and felt the name fits the current state of LLMs: an LLM is like a soul without a body, and the shell is its body, letting it control a computer.

### Why only one tool (`shell`)?

A single shell tool can read, write, run, and build its own workflows; adding more built-in tools mostly adds prompt surface, token cost, and failures the model has to recover from. If a task needs a reusable tool, write a script in the repository and let the model call it.

### Why a plain JSONL file instead of a database or hidden session?

Because explicit beats implicit. A text file you can open, edit, diff, and delete is easier to debug and compose than an opaque store. Moving the file between machines is `scp`; branching a conversation is `git`; cleaning a broken turn is your editor (and the auto-repair is only a safety net for definite corruption).

### Why not a TUI or a long-running daemon?

TUIs are good for interactive chatting, but they are hard to script. gish is a command: it fits in pipelines, cron, git hooks, shell functions, and other agents. If you want a TUI or a daemon, wrap gish or fork it.

### Will Anthropic Messages / Gemini native / Responses APIs be supported?

Not natively. gish only speaks the OpenAI Chat Completions-shaped wire format, and provider differences are handled by `[provider]` passthrough, headers, and `endpoint`. Anthropic and Gemini both offer OpenAI-compatible endpoints; if you need their native protocols, fork gish and add a provider adapter, or put a gateway in front.

### Why no automatic context compaction, memory, cost budget, or sandbox?

These are deliberate non-goals: they add hidden state and policy decisions to a small one-shot tool. Trim the JSONL yourself or with a script; compute cost from JSON `usage`; run gish inside a container or restricted user if you need isolation. Per-result truncation (shell output) keeps individual tool results bounded.

### Why no parallel tool calls or JSON streaming?

Only the first `tool_calls` entry is executed—keeps the loop deterministic and the JSONL linear. JSON output must be one complete object, so streaming is plain-text only.

### Will new features keep coming?

Only when a better design occurs to me or is borrowed, or for major fixes. "Do not multiply entities beyond necessity"—you can fork the repo and add what you want, but composing with shell or other CLI tools is usually better than bloating gish.

### How was this project developed?

Inspiration: after encountering [pi](https://github.com/earendil-works/pi), I thought a minimal harness was a great idea—saving tokens while giving the model room to think. At first I did not believe a single shell tool was enough; I considered giving the model only a Python interpreter and relying on the Python ecosystem. Then I realized that building all the tools needed for a task in Python is just having the model create its own skills—and the number of skills keeps growing, with models often forgetting the original task after building tools. My conclusion: building tools mid-task pollutes the model's context and degrades performance.

Later, the appearance of [FreeHand](https://github.com/microsoft/FreeHand) showed that today's agents can do well with a single bash tool. gish borrows a lot from [FreeHand](https://github.com/microsoft/FreeHand) and [pi](https://github.com/earendil-works/pi); the design details are in [docs/en/design-notes.md](docs/en/design-notes.md).

Implementation: I mainly contributed the ideas, design, and review; most code and docs were written with [DeepSeek](https://www.deepseek.com/) + [pi](https://github.com/earendil-works/pi). Going forward I will try directing AI to run more experiments with gish to explore the boundaries and capabilities of LLMs.

## Thanks

Thanks to all related open-source projects, models, and research, and to everyone who shares selflessly. I hope this project helps you or sparks some ideas.
