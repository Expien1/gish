# Shell 工具

需求依据见 [SPEC.md](./SPEC.md) §8；实现见 [shell.rs](../src/shell.rs)（仅依赖 [types.rs](../src/types.rs)，不依赖 HTTP/JSON/CLI）。

## 工具契约

唯一工具 `shell`，schema 硬编码于 `provider/openai_compat.rs`：

| 参数 | 必填 | 说明 |
|---|---|---|
| `command` | 是 | 交给 shell 执行的命令字符串 |
| `timeout_s` | 否 | 秒（不是毫秒），1..=3600；不填使用默认 600 |

每次执行启动独立进程，工作目录继承 gish 的 cwd，`cd` 不持久化；环境变量继承 gish 进程环境；stdin 指向空设备（Unix `/dev/null`，Windows `NUL`）；stdout 与 stderr 合并为一个输出流。

## 超时与进程树

| 项 | 值 |
|---|---|
| 默认 `DEFAULT_TIMEOUT_S` | 600 秒 |
| 上限 `MAX_TIMEOUT_S` | 3600 秒 |

- 越界（`<1` 或 `>3600`，含非有限数）在启动前拒绝，返回错误文本（模型可见）：`gish: timeout_s must be between 1 and 3600 seconds, got {value}; command not run`。
- 超时杀死整棵进程树：Unix 子进程自成进程组（`process_group(0)`），用 `kill -KILL -<pgid>`；Windows 用 `taskkill /T /F /PID`。
- 非零退出码不是工具失败；只有 spawn 失败返回 `Err`，由循环转成 `exit_code: -1` 的 tool result。

## 输出格式与截断

tool result 结构：

```text
exit_code: <code|none>
stdout:
<合并输出>
[exit <code>, <秒>s]         # 正常结束
[killed after <N>s timeout]  # 超时
[full output: <临时文件路径>]  # 仅截断时出现
```

- 超过 `OUTPUT_MAX_CHARS = 100_000` 字符时中间截断：保留前 50_000 字符 + `\n[gish: output truncated, middle omitted]\n` + 后 50_000 字符；完整输出写入系统临时目录的 `gish-output-<pid>-<nanos>.txt`，路径附在末尾。

## Shell 检测

- Unix：读取 `$SHELL` 取文件名，空则 `bash`；版本取 `<shell> --version` 首行；执行 `<shell> -c <command>`。
- Windows：`PATH` 中有 `pwsh` 则用 PowerShell 7（`pwsh -NoLogo -NoProfile -NonInteractive -Command`）；否则 `powershell.exe`（PowerShell 5.1）。
- PowerShell 5.1 兼容层：PowerShell 5.1 重定向输出默认按 OEM 代码页编码，且语法错误会在任何编码设置执行前中止脚本。gish 把用户命令放入环境变量 `GISH_SHELL_COMMAND`，先用固定安全脚本设置 UTF-8 输出编码，再 `Invoke-Expression` 求值用户命令，并在结束后按 `$Error.Count` / `$LASTEXITCODE` 还原非零退出码。这样语法错误信息也是可读 UTF-8，`exit N` 仍原样传播。
- 检测结果进程内缓存一次。
