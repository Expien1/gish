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

## Shell 解析与配置

- `[runtime] shell`（见 [config.md](config.md)）可指定 shell 路径或 PATH 中的名称；不填时自动探测：Unix 读取 `$SHELL`（失败则 PATH 中 `bash`），Windows 查找 `pwsh` → `powershell.exe` → 系统目录 PowerShell。
- 解析结果统一为**绝对路径 + 类型**，按类型构造命令：
  - `bash`/`zsh`/`sh`/`dash`/`ksh`/`fish`/`ash`：`<path> -c <command>`
  - `pwsh`：`<path> -NoLogo -NoProfile -NonInteractive -Command <command>`
  - `powershell.exe`（5.1）：同样参数，并加 UTF-8/退出码兼容层（命令经 `GISH_SHELL_COMMAND` 环境变量 + `Invoke-Expression`，先设置 UTF-8 输出编码，再从 `$Error`/`$LASTEXITCODE` 还原退出码）
  - `cmd.exe`：`<path> /D /C <command>`
  - 其它未知 shell 在启动前以退出码 2 报配置错误
- 自动探测到的绝对路径会写回配置文件（保留其余内容与注释），之后运行不再探测；已配置的名称/相对路径也会规范化为绝对路径写回。
- `shell` 工具 description（英文）包含执行环境信息：`Current shell: <绝对路径> (<类型>).`，并尽量精简（不堆叠语法提示），让模型根据实际 shell 自行选择语法；同一配置下 description 保持稳定，不影响前缀缓存。
- PowerShell 5.1 兼容层：PowerShell 5.1 重定向输出默认按 OEM 代码页编码，且语法错误会在任何编码设置执行前中止脚本。gish 把用户命令放入环境变量 `GISH_SHELL_COMMAND`，先用固定安全脚本设置 UTF-8 输出编码，再 `Invoke-Expression` 求值用户命令，并在结束后按 `$Error.Count` / `$LASTEXITCODE` 还原非零退出码。这样语法错误信息也是可读 UTF-8，`exit N` 仍原样传播。
- 每次运行只解析一次 shell，并把绝对路径写回当前生效配置文件的 `[runtime] shell`；之后运行直接读取配置，不再探测。
