# CLI 接口

需求依据见 [SPEC.md：CLI 接口](./SPEC.md#5-cli-接口)、[输入处理](./SPEC.md#7-输入处理)；完整上手教程见 [guide.md](guide.md)。

## 用法

```text
gish [OPTIONS] [MESSAGE...]
gish --init [OPTIONS] [PROMPT...]
gish --obfuscate-key [OPTIONS]
gish --version
```

## 参数

| 参数 | 简写 | 说明 |
|---|---|---|
| `--context <path>` | `-c` | JSONL 上下文文件；默认 `gish.jsonl` |
| `--config <path>` | `-f` | 指定 TOML 配置文件；给出后不再自动查找 `gish.toml`/用户配置，仅使用默认值 + 该文件；缺失/非法退出 2 |
| `--input <value>` | 无 | 一条 user 输入：值为已存在文件路径时读取全文，否则按字面文本 |
| `--init` | `-i` | 生成上下文模板（默认 `gish.jsonl`；已存在退出 2）与 `gish.toml` 模板（已存在保留并在 stderr 提示），stdout 为空，退出 0；system 提示词来自位置参数（已存在文件路径读全文，否则字面文本，多个参数空格连接）或管道 stdin（空 stdin 忽略），都没有时用内置默认提示词；两种来源同时给出退出 2；不能与 `--input`/`--json`/`--version`/`--obfuscate-key`/`--show-*`/`--no-tools` 同用（退出 2） |
| `--obfuscate-key` | 无 | 仅混淆配置中的明文 `api_key` 并写回来源文件后退出 0（不读上下文、不发请求；忽略 `[runtime] obfuscate_api_key` 开关；已混淆则校验后保持不变）；缺 `api_key` 退出 2；不能与 `--init`/`--version`/`--input`/`--json`/`--show-*`/`--no-tools`/位置参数同用（退出 2） |
| `--version` | `-v` | 打印 `gish <version>` 后退出 0 |
| `--json` | `-j` | 输出格式设为 JSON（等价 `[output] format = "json"`）；不能与 `--init`/`--version`/`--obfuscate-key` 同用 |
| `--show-metadata` | 无 | 仅 JSON 格式有效：输出汇总 `usage`（prompt/completion/cache）；纯文本下报错退出 2 |
| `--show-tools <mode>` | 无 | 工具输出粒度：`off`（默认）/ `call_only`（仅命令）/ `all`（命令 + 模型可见结果）；显式给出时覆盖 `[output] tools` |
| `--show-thinking` | 无 | 输出中包含模型 `reasoning_content`（默认不输出） |
| `--no-tools` | `-nt` | 关闭 shell 工具调用（纯文本聊天）：请求省略 `tools`/`tool_choice`，不执行命令，一轮结束；覆盖 `[runtime] enable_tools = false`；与只控制显示的 `--show-tools` 不同 |
| `--color <mode>` | 无 | 终端颜色：`auto`（默认，按 TTY/NO_COLOR/TERM 自动）、`always`、`never`；JSON stdout 永不着色 |
| `--help` | `-h` | 打印用法说明后退出 0 |
| `MESSAGE...` | — | 位置输入，与 `--input` 语义相同；与 `--init` 同用时为 system 提示词（文本或已存在文件路径） |

短选项只给常用参数：`-c`、`-f`、`-j`、`-i`、`-nt`、`-v`、`-h`（`-nt` 解析前映射为 `--no-tools`）；`--input`、`--obfuscate-key`、三个 `--show-*` 与 `--color` 无短选项。`--help` 以 Unix 哲学简述开头，按 Input / Files / Tools / Output / Info 分组，无示例段；参数解析错误只输出首行错误与 `Try 'gish --help' for usage.`。

`--input "hi"` 与 `"hi"` 等价；位置参数作为文件路径存在时读取文件内容。选项可写在消息前或后（消息以 `-` 开头时用 `--` 结束选项解析）。

## 输入处理

来源：`--input <value>`、位置参数 `MESSAGE...`、非终端 stdin（空 stdin 不算输入），三选一；同时提供多种退出 2。`--init` 时改用位置参数与 stdin 解析 system 提示词（规则同上，`--input` 不可用）。识别到的输入包装为 `{"role":"user","content":"..."}` 追加到上下文文件末尾（追加而非替换）。

三种都没有时：若 JSONL 最后一条为 `role:"user"` 则作为待处理输入运行；否则 stderr 输出提示并以退出码 0 退出（纯文本 stdout 为空；JSON 格式输出 `{"messages":[]}`，开启 metadata 时为 `{"messages":[],"usage":null}`）。

## 输出与诊断

- **stdout** 只输出用户选择的内容：默认是模型最终回答（纯文本）；开启 `--show-tools`/`--show-thinking` 时按事件顺序追加命令/模型可见结果/reasoning；`--json` 时输出一份 JSON（详见 [json.md](json.md)）。
- **stderr** 输出所有诊断：警告、上下文修复通知、错误；**JSON 模式下错误也只写 stderr**，不污染 stdout。
- 纯文本可实时输出（工具调用/结果/思考按发生顺序写入）；JSON 在运行结束时输出单个对象（配置的 `max_turns` 达到时也会输出已收集的 messages/usage）。
- 纯文本不输出 metadata；`--show-metadata` 仅在 JSON 下可用。
- 颜色（`color=auto` 且对应流为终端时生效；重定向/管道自动无色，`--color=always` 强制，`--color=never` 关闭；JSON stdout 始终无色；参数解析错误同样遵守 `--color`）：
  - stdout 按内容类型：最终回答默认色；过程内容（reasoning、工具结果）暗色；工具调用（含解析失败时显示的原始 arguments）青色。
  - stderr 按诊断级别（由重到轻）：
    1. **错误**（红色）：操作无法继续、非零退出（配置/用法/解析失配/解密失败/HTTP 非 2xx 等）。
    2. **警告**（黄色）：可继续或降级的异常与自动修复通知（上下文修复、system 被改、忽略多余 `tool_calls`、写回失败等）；警告不一定退出 0——达到 `max_turns` 为警告并退出 3。
    3. **通知/状态**（默认色）：正常结果与确认（`created ...`、`obfuscated api_key ...`、`already obfuscated; unchanged`、`no pending user input`）。
    4. **次要提示/细节**（暗色）：附属于错误或警告的补充信息（`Try 'gish --help' for usage.`、`last tool result`）。
  - 边界：致命冲突是错误（如 `--init` 目标上下文已存在，退出 2），可保留并继续的是警告（如 `--init` 配置模板已存在，退出 0）；工具执行失败（非零退出、非法 arguments、spawn 失败）是暗色的模型可见 tool 结果（`gish: ...` + `[exit: -1]`），不是 gish 的 stderr 错误。

## 退出码

| 码 | 含义 |
|---|---|
| 0 | 成功：模型返回最终文本、`--init` 成功、`--version`、或无待处理输入 |
| 1 | 运行时错误：I/O、context 解析、provider 解析/传输失败 |
| 2 | 配置/使用错误：缺 `api_key`、配置缺失/非法、上下文文件不存在、多输入来源、动作参数（`--init`/`--obfuscate-key`）与运行参数冲突、`--init` 目标已存在或多个提示词来源、`--show-metadata` 配合纯文本、`--json` 与动作参数冲突等 |
| 3 | 配置了正整数 `[runtime] max_turns` 并达到上限仍未获得纯文本回答（默认无限不触发） |
| 4 | Provider 返回 HTTP 非 2xx |

## 错误信息要点

- `gish: api_key not set in config`
- `gish: line N: invalid JSON line (...); repair.invalid_lines is false`（退出 1，不改文件）
- `gish: broken tool pairing (...); repair.tool_pairing is false`（退出 1，不改文件）
- `gish: malformed obfuscated api_key ...`（`api_key` 带 `gish-enc:` 前缀但格式非法，退出 2）
- `gish: api_key cannot be decrypted on this machine (machine_id changed or config edited); replace it with the plaintext key`（退出 2）
- `gish: invalid configuration: <原因>`
- `gish: context file not found: <path>; run \`gish --init\` (or \`gish --init --context <path>\`) first`
- `gish: multiple input sources provided; provide exactly one of --input, positional argument, or stdin`
- `gish: --json cannot be combined with --init, --version, or --obfuscate-key`
- `gish: <option> cannot be combined with --obfuscate-key`（`option` 为 `--init`/`--version`/`--input`/`--show-*`/`--no-tools`/`MESSAGE`）
- `gish: <option> cannot be combined with --init`（`option` 为 `--input`/`--version`/`--obfuscate-key`/`--show-tools`/`--show-thinking`/`--show-metadata`/`--no-tools`）
- `gish: multiple system prompt sources provided; provide positional text/file or stdin, not both`
- `gish: --show-metadata requires JSON output (--json or [output] format = "json")`
- `gish: multiple tool_calls returned; only the first is executed`
- `gish: tool_calls returned but tools are disabled; ignoring them`
- `gish: tools are disabled but the context contains tool messages; providers may reject them`
- `gish: MAX_TURNS reached without final answer`（仅在配置正整数 `max_turns` 并达到上限时，退出码 3）
