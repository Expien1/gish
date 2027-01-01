<p align="center">
  <img src="docs/img/gish.svg" alt="gish logo" width="120">
</p>

<h1 align="center">gish</h1>

<p align="center"><a href="docs/zh/README.md">简体中文</a> | English</p>

This is a new take on plain command-line LLM interaction: a more flexible, simpler CLI tool for calling agents, guided by Unix philosophy, instead of only using a TUI to emulate a GUI. TUIs are great too (this project was developed with [earendil-works/pi](https://github.com/earendil-works/pi)), but I believe there should be another, purely command-line way to interact with LLMs.

Treat an LLM as a black box: text in, text out. Isn't that just a text-stream processing tool? Could we turn it into a Unix-like command-line tool?

So gish is not a long-running chat program; it is a one-shot CLI tool that runs, writes its output, and exits. It stores conversation state in an external file—each context file is effectively a session, and every run appends to that file. Since the context is JSONL, we can manage agents' context directly according to the JSONL format.

This JSONL file maps line-by-line to the `messages` array sent to the model. I tried simplifying the context into a more human-readable form, but there is not much that can really be simplified. So why not expose the entire `messages` field? For people who need to manage context, it is clearer and more intuitive—explicit beats implicit.

gish is actually not much of a harness: it only has a single shell tool call, and is more like an API transceiver; other capabilities are mostly delegated to the external shell that invokes gish. For example, combine it with [git](https://git-scm.com/) to manage context files and you get multi-branch conversations; use your imagination and creativity—you can compose the harness functionality you want entirely with shell scripts and other command-line tools.

Even further: you can let agents invoke gish themselves to dispatch other agents—that is another reason `shell` is the only tool. gish is naturally suited to multi-agent use: each context file is an agent, managing those files means managing agents, and their outputs are plain text. How that text flows determines how agents communicate and collaborate. That flexibility is what Unix philosophy gives you, and it does not go out of date in the AI era.


## Core features

1. Manage conversation state with external files
2. Composable, Unix-philosophy output
3. Minimal tool use: only one `shell` tool
4. Simple, small, easy to understand, minimal dependencies
5. Natural multi-agent support: one context file per agent

## Installation

### From [crates.io](https://crates.io/)

```sh
cargo install gish-agent
gish --version  # check the installation
```

> The crates.io package is named `gish-agent`; the installed binary is `gish`.

### From GitHub Releases

Each release provides archives for Linux x86_64, macOS x86_64/arm64, and Windows x86_64. Extract the archive and put `gish` (or `gish.exe` on Windows) on your `PATH`.

### Build from source

```sh
cargo build --release
# Linux/macOS: target/release/gish
# Windows:     target\release\gish.exe
```

See [docs/en/publishing.md](docs/en/publishing.md) for the release process and platform packaging.

## Quick start

```sh
gish --init "system prompt"  # create gish.jsonl and a gish.toml template (never overwrites)
# Edit gish.toml: fill in [provider] api_key, base_url, model
gish "hello"                 # uses ./gish.jsonl by default, prints only the final answer
gish -c ctx.jsonl "continue" # use an existing context file to continue a conversation
echo "explain this project" | gish  # input via stdin
gish prompt.txt              # read a file as input (literal text if the file does not exist)
```

See [docs/en/cli.md](docs/en/cli.md) for all options, conflict rules, and exit codes; see [docs/en/guide.md](docs/en/guide.md) for the complete tutorial.

## Usage examples

### Configuration and API key

Configuration lives in `gish.toml` (`gish --init` generates a template with empty required `[provider]` fields and explicit defaults for the other tables). Provider-specific optional fields live in [`templates/providers/`](templates/providers/) (one file per vendor, with official docs links):

```toml
[provider]                    # model / endpoint / key (all required; no vendor defaults)
api_key = "sk-..."            # required; may hold gish-enc:... after first-run obfuscation
base_url = "https://api.deepseek.com"   # required; API base URL without /chat/completions
model = "deepseek-flash"      # required; model name
# endpoint = "https://host/v1/chat/completions"   # optional full URL override (wins over base_url)
# Any other [provider] key is merged into the request body as-is, e.g.
# thinking = { type = "enabled" }, reasoning_effort = "high", max_tokens = 4096;
# extra headers via: headers = { "X-Custom" = "value" }

[runtime]                     # execution environment
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"  # auto-detected if omitted
max_turns = 0                 # 0 = unlimited (default), positive = hard limit
obfuscate_api_key = true      # obfuscate a plaintext api_key and write it back on first run
enable_tools = true           # false = plain text chat

[output]                      # output policy
format = "text"               # text | json
metadata = false              # JSON only: include aggregate usage
tools = "off"                 # off | call_only | all
thinking = false              # include reasoning_content
stream = false                # stream plain-text output (not with format = "json")
color = "auto"                # auto | always | never

[repair]                      # context auto-repair switches (default true)
invalid_lines = true          # delete malformed JSON lines after line 1 and write back
tool_pairing = true           # drop unpaired tool / tool_calls messages and write back
```

Configuration lookup order:

Built-in defaults (runtime/output/repair only; gish has no vendor defaults for `base_url`/`model`) → user config (`$XDG_CONFIG_HOME/gish/config.toml` or `~/.config/gish/config.toml`) → nearest project `gish.toml` (walking up from cwd to the git root); fields override layer by layer. `-f/--config <path>` uses only built-in defaults + that file.

The API key is read only from configuration (no environment variables, no `--api-key`, never written to stdout/JSONL/logs).

API key obfuscation:

By default, a plaintext `api_key` is obfuscated using this machine's `machine_id` plus a nanosecond timestamp and written back to the config file that supplied the key—only that line is replaced, everything else is preserved; subsequent calls decrypt before use.

- **Obfuscation, not encryption**: after moving to another machine or reinstalling the OS, you must re-enter the plaintext key.
- `obfuscate_api_key = false` only disables automatic write-back (it cannot decrypt existing ciphertext).
- You can also run `gish --obfuscate-key` to obfuscate and exit.

See [docs/en/config.md](docs/en/config.md) for all fields and design rationale.

### Context JSONL and auto-repair

The context is a single JSONL file (default `gish.jsonl`); each line is an [OpenAI](https://platform.openai.com/docs/api-reference/chat) native message, and the whole file is the conversation history—think of it as the session. It is editable by hand: as long as line 1 is a valid `system` message and the remaining lines are valid messages (or repairable by `[repair]`), it can run (semantic issues such as unknown roles are left to the API). Continuing a conversation means running the same file again (or appending a `role: "user"` line and running `gish`).

```json
{"role":"system","content":"You are gish, a terminal assistant. ..."}
{"role":"user","content":"list .rs files"}
{"role":"assistant","content":null,"reasoning_content":"...","tool_calls":[{"id":"call_1","type":"function","function":{"name":"shell","arguments":"{\"command\":\"ls *.rs\"}"}}]}
{"role":"tool","tool_call_id":"call_1","content":"demo.rs\n[exit: 0, 0.2s]"}
{"role":"assistant","content":"There is one demo.rs in the current directory.","reasoning_content":"..."}
```

> Line 1 must be `system`; `system` lines elsewhere are ignored with a warning; blank lines are ignored.

Auto-repair:

- Controlled per-item by `[repair]`, on by default.
- When enabled, malformed JSON lines after line 1, orphan `tool` messages, and unpaired `tool_call`s are deleted, written back, and reported one by one.
- When the corresponding switch is off, gish reports an error with line numbers and does not modify the file.

See [docs/en/context.md](docs/en/context.md) for format details, repair rules, and examples.

### Shell tool

The model's only tool is `shell`; its schema is hard-coded in the binary and never stored in the context file:

```toml
[runtime]
# Auto-detected if omitted; on Windows you can also use Git Bash's sh.exe
shell = "C:\\Program Files\\Git\\bin\\sh.exe"
```

- Each call runs in a fresh process: working directory inherits gish's cwd (`cd` is not persisted), environment is inherited, stdin points to the null device; stdout and stderr are merged into one stream.
- Timeouts kill the whole process tree (Unix process group / Windows `taskkill /T /F`); a non-zero exit code is a normal result for the model to interpret.
- Auto-detection: Unix `$SHELL` → `bash`; Windows `pwsh` → `powershell` → system PowerShell; the absolute path is written back to the config (when a config file exists).
- The tool description includes `Current shell: <absolute path> (<type>).` so the model knows the shell syntax on its first turn.
- With tools disabled (`-nt/--no-tools` or `enable_tools = false`), requests omit `tools`; the model has no callable tools, and any returned `tool_calls` are warned about and ignored so the reply is plain text.

See [docs/en/shell.md](docs/en/shell.md) for the full contract, timeouts, and PowerShell compatibility layer.

### Output and JSON

```sh
gish --show-thinking "task"                # include reasoning
gish --stream "task"                       # or -s: stream plain-text output incrementally
gish --show-tools call_only "task"         # show tool commands
gish -j --show-metadata "task"             # JSON output for this run
gish -j --show-metadata "task" | jq .usage # extract aggregate usage for this run
gish --print-request                       # preview endpoint, masked headers, body (no network)
gish --dry-run "task"                      # preview the first request incl. this input (no writes/network)
```

- stdout/stderr separation: stdout carries only the output you requested (the final answer by default) and is pipe-friendly; errors, warnings, and repair notices go to stderr.
- JSON mode: with `-j/--json` or `[output] format = "json"`, a successful run prints one JSON object `{"messages":[...],"usage":{...}?}`.
  - `messages` contains only model-generated messages from this run, filtered by `tools`/`thinking`.
  - `--show-metadata` (or `metadata = true`) adds aggregate `usage`.
  - Using `--show-metadata` with plain-text output is an error.
- `jq` example: the command above uses [jq](https://jqlang.org/) to extract `usage` (the aggregate for this run).

Exit codes:

- 0 success / `--init` / `--version` / no pending input
- 1 runtime error
- 2 configuration / usage error
- 3 reached the configured positive `max_turns` limit
- 4 provider returned HTTP non-2xx

See [docs/en/cli.md](docs/en/cli.md) and [docs/en/json.md](docs/en/json.md).

### A fun trick

Since commands are text and LLM output is text, does that mean an LLM can "run" commands even without the shell tool?

> [!WARNING]
> This trick pipes model output straight into a shell with no confirmation or sandbox. Model hallucinations or prompt injection could execute dangerous commands. Only use it when you trust the model output and accept the risk; consider removing `| sh` first and reviewing the output manually.

```sh
gish --init "Only output Bash commands, no prose or code fences" # write the system prompt
# -nt disables tools and prints the model's text directly
gish -nt "count the lines of rs code in this project excluding comments" | sh
```

The LLM prints one long command, which is piped to `sh` and executed to produce the result (this example assumes a POSIX shell; on Windows use Git Bash or similar). Wrap those few lines in a function and you have a natural-language interpreter that turns English into shell commands.

If you enjoy LLMs and the command line, you will probably enjoy gish as a toy too.

## How it works

At its core, gish sends requests to an LLM provider, receives responses, and does simple processing and storage. For details, see the AI-assisted documentation and git history, e.g. [docs/en/architecture.md](docs/en/architecture.md), [docs/en/context.md](docs/en/context.md), and [docs/en/SPEC.md](docs/en/SPEC.md). `docs/en/SPEC.md` is the requirements document that ran through the whole project; reading its history traces the development process—mostly built by conversing with AI from the requirements document to the current project, with only minor manual edits.

## Known boundaries and caveats

- The model can run arbitrary shell commands, including modifying the context file's `system` message; the system hash check only warns on stderr at the end of a run—it does not block or restore anything, and there is no sandbox or approval flow.
- The full context history is sent to the configured API; do not put sensitive data in it. `gish.toml` contains your key—add it to `.gitignore` and restrict permissions.
- `api_key` obfuscation is not encryption (recoverable on the same machine); after moving machines or reinstalling, you must re-enter the plaintext key (`obfuscate_api_key = false` only disables automatic write-back and cannot decrypt existing ciphertext).
- Currently unsupported: streaming with JSON output (streaming is plain-text only), parallel tool calls (only the first `tool_calls` entry runs), automatic context compaction, session database, TUI; trim long contexts manually. Streaming flags: `--stream` / `[output] stream`; interrupted streams may leave partial text on stdout and never append a partial message to the context.
- Provider adaptation is configuration-only: any extra `[provider]` key is passed through into the request body, extra HTTP headers go in `headers`, and unknown response fields (message/tool-call/function) are preserved verbatim in the JSONL. gish-managed fields (`messages`, `tools`, `tool_choice`, `stream`, `Authorization`, `Content-Type`) cannot be overridden; see [docs/en/config.md](docs/en/config.md) and the vendor fragments in [`templates/providers/`](templates/providers/). Preview a request with `--print-request` (current context) or `--dry-run` (with pending input, no writes).
- Concurrent runs on the same context file have no file lock and results are not guaranteed; use separate context files and working directories for multiple agents. Models can recursively invoke gish through shell, but there is no recursion depth or budget limit.
- Ctrl+C has no signal handling; Unix shell commands keep running in their own process group, and interrupted streams may leave partial stdout (never a partial context message). See [docs/en/limitations.md](docs/en/limitations.md#interruption-ctrlc--sigint).
- Tested only with DeepSeek; other [OpenAI](https://platform.openai.com/docs/api-reference/chat)-compatible providers require you to verify authentication, endpoint paths, and field support — start from the fragments in [`templates/providers/`](templates/providers/) (each links official docs and a verified date). Linux/macOS code paths are implemented but this repository was tested on Windows.

See [docs/en/limitations.md](docs/en/limitations.md) for the complete list of known boundaries, caveats, and notes.

## Documentation index

| Document | Contents |
|---|---|
| [docs/en/guide.md](docs/en/guide.md) | Complete tutorial: all options, preview modes, streaming, config/context/shell, output, multi-agent |
| [docs/en/cli.md](docs/en/cli.md) | CLI options, conflict rules, input handling, colors, exit codes, error messages |
| [docs/en/config.md](docs/en/config.md) | Config lookup/layering, four tables, passthrough/headers/endpoint, template, `api_key` obfuscation |
| [docs/en/context.md](docs/en/context.md) | Context JSONL format, message fields, auto-repair and `[repair]`, system hash |
| [docs/en/shell.md](docs/en/shell.md) | Shell tool contract, timeouts, process tree, truncation, cross-platform detection, PowerShell 5.1 layer |
| [docs/en/json.md](docs/en/json.md) | JSON output structure, messages filter rules, aggregate usage |
| [docs/en/architecture.md](docs/en/architecture.md) | Module responsibilities, dependency direction, data flow, key decisions |
| [docs/en/limitations.md](docs/en/limitations.md) | Complete list of known boundaries and caveats |
| [docs/en/testing.md](docs/en/testing.md) | Test layers, coverage, and check commands |
| [docs/en/design-notes.md](docs/en/design-notes.md) | Design references and tradeoff rationale |
| [docs/en/publishing.md](docs/en/publishing.md) | crates.io / GitHub Releases publishing and GitHub Actions guide |
| [docs/en/SPEC.md](docs/en/SPEC.md) | Requirements and design constraints (topic docs are the single source of truth for contracts) |

## Q&A

### Why the name gish?

It comes from a combination of the first few letters of “Ghost In the SHell”. I had just watched *Ghost in the Shell* and felt the name fits the current state of LLMs: an LLM is like a soul without a body, and the shell is its body, letting it control a computer.

### Will new features keep coming?

Only if a better design occurs to me or is borrowed, or for major fixes. "Do not multiply entities beyond necessity"—you can fork the repo and have AI add whatever you want, but I encourage composing what you need with shell or other CLI tools rather than bloating gish.

### Will Anthropic API support be added?

Not for now; fork it and add support yourself if you need it.

### How was this project developed?

Inspiration: after encountering [pi](https://github.com/earendil-works/pi), I thought a minimal harness was a great idea—saving tokens while giving the model room to think. At first I did not believe a single shell tool was enough; I considered giving the model only a Python interpreter and relying on the Python ecosystem. Then I realized that building all the tools needed for a task in Python is just having the model create its own skills—and the number of skills keeps growing, with models often forgetting the original task after building tools. My conclusion: building tools mid-task pollutes the model's context and degrades performance.

Later, the appearance of [FreeHand](https://github.com/microsoft/FreeHand) showed that today's agents can do well with a single bash tool. gish borrows a lot from [FreeHand](https://github.com/microsoft/FreeHand) and [pi](https://github.com/earendil-works/pi); I had AI write the details into [docs/en/design-notes.md](docs/en/design-notes.md).

Implementation: I mainly contributed the ideas, design, and review; most code and docs (the Chinese README is mine) were written with [DeepSeek](https://www.deepseek.com/) + [pi](https://github.com/earendil-works/pi). Going forward I will try directing AI to run more experiments with gish to explore the boundaries and capabilities of LLMs.

## Thanks

Thanks to all related open-source projects, models, and research, and to everyone who shares selflessly. I hope this project helps you or sparks some ideas.
