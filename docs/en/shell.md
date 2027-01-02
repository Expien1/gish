# Shell Tool

See [SPEC.md: Shell Tool Contract](SPEC.md#8-shell-tool-contract) for requirements; implementation in [shell.rs](../../src/shell.rs) (depends only on the standard library—no HTTP/JSON/CLI dependency).

## Tool contract

The only tool is `shell`; its schema is hard-coded in `tools.rs`:

| Parameter | Required | Description |
|---|---|---|
| `command` | yes | Command string passed to the shell |
| `timeout_s` | no | Seconds (not milliseconds), 1..=3600; defaults to 600 |

Each call starts a fresh process: cwd inherits gish's cwd (`cd` is not persisted); env vars inherit gish's environment; stdin points to the null device (Unix `/dev/null`, Windows `NUL`); stdout and stderr are merged into one stream.

## Timeouts and process tree

| Item | Value |
|---|---|
| Default `DEFAULT_TIMEOUT_S` | 600 seconds |
| Max `MAX_TIMEOUT_S` | 3600 seconds |

- Out-of-range values (`<1` or `>3600`, including non-finite) are rejected before spawn, returning model-visible error text: `gish: timeout_s must be between 1 and 3600 seconds, got {value}; command not run`.
- On timeout the whole process tree is killed: Unix children form their own process group (`process_group(0)`) and `kill -KILL -<pgid>` is used; Windows uses `taskkill /T /F /PID`.
- Because Unix children are in their own process group, a terminal Ctrl+C (SIGINT) kills gish but **not** the running tool command; see [limitations.md](limitations.md#interruption-ctrlc--sigint).
- A non-zero exit code is not a tool failure; only argument validation failures (e.g. out-of-range `timeout_s`) or spawn failures return `Err`, which the loop turns into a tool result of `gish: <reason>\n[exit: -1]`.

## Output format and truncation

Tool result structure:

```text
<merged stdout+stderr output>
[full output: <temp file path>]  # only when truncated
[exit: <code|none>, <time>s]     # normal completion, always the last line
[timeout: killed after <N>s]     # timeout, replaces the status line
```

- No `exit_code:`/`stdout:` header lines; empty output leaves only the status line. The status line alone expresses the result and is always last.
- Tool errors from invalid arguments / argument validation / spawn failure uniformly use `gish: <reason>\n[exit: -1]`.
- In plain-text `--tool-output all`, tool results render in faint gray (darker than dim reasoning), tool commands in cyan, and the final answer in the default color.
- Above `[runtime] max_tool_result_chars` characters (default `20000`; `0` disables truncation), the middle is truncated to the configured number of characters: first half + `\n[gish: output truncated, middle omitted]\n` + second half (for odd limits the tail gets the extra character); the full output is saved to a system temp file `gish-output-<pid>-<nanos>.txt`, with its path appended before the status line.

## Shell resolution and config

- `[runtime] shell` (see [config.md](config.md)) accepts a shell path or a name in `PATH`; when omitted it auto-detects: Unix reads `$SHELL` (fallback `bash` in PATH), Windows looks for `pwsh` → `powershell.exe` → system-directory PowerShell.
- Resolution always yields an **absolute path + family**, building commands by family:
  - `bash`/`zsh`/`sh`/`dash`/`ksh`/`fish`/`ash`: `<path> -c <command>`
  - `pwsh`: `<path> -NoLogo -NoProfile -NonInteractive -Command <command>`
  - `powershell.exe` (5.1): same args plus UTF-8/exit-code compatibility wrapper (see below)
  - `cmd.exe`: `<path> /D /C <command>`
  - Unknown shells fail with a config error (exit 2) before spawn
- When a config file source exists, the resolved absolute path is written back to the effective config file (other content and comments preserved); later runs read it directly without detection. Configured names/relative paths are normalized to absolute paths and written back too.
- The `shell` tool description (English) includes the execution environment: `Current shell: <absolute path> (<type>).`, kept minimal (no list of syntax tips) so the model chooses syntax for the real shell; the description stays stable within a config and never breaks the cached prefix.
- PowerShell 5.1 compatibility layer: its redirected output defaults to the OEM code page, and syntax errors abort before any encoding setup can run. gish passes the user command in `GISH_SHELL_COMMAND`, and a fixed outer script enables UTF-8 output encoding before evaluating with `Invoke-Expression`, then derives the non-zero exit status from `$Error.Count` / `$LASTEXITCODE`, so syntax errors are readable UTF-8 too and `exit N` propagates unchanged.
