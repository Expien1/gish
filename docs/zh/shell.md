# Shell 工具

需求见 [SPEC.md：Shell 工具契约](SPEC.md#8-shell-工具契约)；实现位于 [shell.rs](../../src/shell.rs)（只依赖标准库——不依赖 HTTP/JSON/CLI）。

## 工具契约

唯一工具是 `shell`；其 schema 硬编码在 `tools.rs` 中：

| 参数 | 必填 | 说明 |
|---|---|---|
| `command` | 是 | 传给 shell 的命令字符串 |
| `timeout_s` | 否 | 秒（不是毫秒），1..=3600；默认 600 |

每次调用启动全新进程：cwd 继承 gish 的 cwd（`cd` 不持久化）；环境变量继承 gish 的环境；stdin 指向空设备（Unix `/dev/null`，Windows `NUL`）；stdout 与 stderr 合并为一条流。

## 超时与进程树

| 项 | 值 |
|---|---|
| 默认 `DEFAULT_TIMEOUT_S` | 600 秒 |
| 最大 `MAX_TIMEOUT_S` | 3600 秒 |

- 越界值（`<1` 或 `>3600`，包括非有限值）在 spawn 之前被拒绝，返回模型可见的错误文本：`gish: timeout_s must be between 1 and 3600 seconds, got {value}; command not run`。
- 超时时杀死整棵进程树：Unix 子进程组成自己的进程组（`process_group(0)`）并使用 `kill -KILL -<pgid>`；Windows 使用 `taskkill /T /F /PID`。
- 由于 Unix 子进程处于自己的进程组，终端 Ctrl+C（SIGINT）会杀死 gish，但**不会**杀死正在运行的命令；见 [limitations.md](limitations.md#中断ctrlc--sigint)。
- 非零退出码不是工具失败；只有参数校验失败（例如 `timeout_s` 越界）或 spawn 失败才返回 `Err`，循环会把它转换为工具结果 `gish: <reason>\n[exit: -1]`。

## 输出格式与截断

工具结果结构：

```text
<合并后的 stdout+stderr 输出>
[full output: <临时文件路径>]  # 仅在截断时出现
[exit: <code|none>, <time>s]     # 正常完成，总是最后一行
[timeout: killed after <N>s]     # 超时，替换状态行
```

- 没有 `exit_code:`/`stdout:` 头部行；输出为空时只留下状态行。状态行单独表达了结果，并且总是在最后。
- 来自非法参数 / 参数校验 / spawn 失败的工具错误统一使用 `gish: <reason>\n[exit: -1]`。
- 在纯文本 `--tool-output all` 下，工具结果渲染为暗灰（比暗色推理更深），工具命令为青色，最终回答为默认色。
- 超过 `[runtime] max_tool_result_chars` 个字符（默认 `20000`；`0` 关闭截断）时，中间部分截断为配置的字符数：前半 + `\n[gish: output truncated, middle omitted]\n` + 后半（上限为奇数时后一半多一个字符）；完整输出保存到系统临时文件 `gish-output-<pid>-<nanos>.txt`，其路径附在状态行之前。

## shell 解析与配置

- `[runtime] shell`（见 [config.md](config.md)）接受 shell 路径或 PATH 中的名称；省略时自动探测：Unix 读取 `$SHELL`（回退 PATH 中的 `bash`），Windows 依次查找 `pwsh` → `powershell.exe` → 系统目录 PowerShell。
- 解析始终得到**绝对路径 + 家族**，并按家族构造命令：
  - `bash`/`zsh`/`sh`/`dash`/`ksh`/`fish`/`ash`：`<path> -c <command>`
  - `pwsh`：`<path> -NoLogo -NoProfile -NonInteractive -Command <command>`
  - `powershell.exe`（5.1）：同样参数加 UTF-8/退出码兼容包装（见下）
  - `cmd.exe`：`<path> /D /C <command>`
  - 未知 shell 在 spawn 之前以配置错误（退出 2）失败
- 当存在配置文件来源时，解析出的绝对路径会写回生效的配置文件（保留其余内容与注释）；之后的运行直接读取它而不再探测。配置的名称/相对路径也会被规范化并写回为绝对路径。
- `shell` 工具描述（英文）包含执行环境：`Current shell: <absolute path> (<type>).`，保持极简（不列出语法提示），让模型针对真实 shell 选择语法；描述在配置内保持稳定，不会破坏缓存的前缀。
- PowerShell 5.1 兼容层：其重定向输出默认使用 OEM 代码页，而语法错误会在任何编码设置执行前中止。gish 通过 `GISH_SHELL_COMMAND` 传递用户命令，一个固定的外层脚本先启用 UTF-8 输出编码，再用 `Invoke-Expression` 求值，然后根据 `$Error.Count` / `$LASTEXITCODE` 推导非零退出状态，因此语法错误也是可读的 UTF-8，且 `exit N` 会原样传递。
