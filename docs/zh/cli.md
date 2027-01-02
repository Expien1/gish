# CLI 接口

需求见 [SPEC.md：CLI 接口](./SPEC.md#5-cli-接口) 与 [输入处理](./SPEC.md#7-输入处理)；完整教程见 [guide.md](guide.md)。

## 用法

```text
gish [OPTIONS] [MESSAGE...]
gish --init [OPTIONS] [PROMPT...]
gish --obfuscate-key [OPTIONS]
gish --version
gish --help
```

## 选项

| 选项 | 简写 | 说明 |
|---|---|---|
| `--context <path>` | `-c` | JSONL 上下文文件；默认 `gish.jsonl` |
| `--config <path>` | `-f` | 显式 TOML 配置文件；只用内置默认值 + 该文件（不做默认查找）；缺失/非法退出 2 |
| `--input <value>` | 无 | 一条 user 输入：值为已存在文件路径时读取全文，否则按字面文本 |
| `--init` | `-i` | 创建上下文与配置模板后退出（见 [初始化](#初始化--init)） |
| `--obfuscate-key` | 无 | 混淆配置中的明文 `api_key` 并写回来源文件，然后退出；不读上下文、不发请求 |
| `--version` | `-v` | 打印 `gish <version>` 并以 0 退出 |
| `--format <text\|json\|jsonl>` | 无 | 输出格式：`text`（默认）、`json` 或 `jsonl`；覆盖 `[output] format` |
| `--stream` | `-s` | 增量流式输出纯文本；覆盖 `[output] stream`（与 `json`/`jsonl` 输出冲突） |
| `--no-stream` | 无 | 不流式；结束时一次性打印结果；覆盖 `[output] stream = true` |
| `--thinking-output` | 无 | 输出中包含模型 `reasoning_content`；覆盖 `[output] thinking` |
| `--no-thinking-output` | 无 | 不输出模型 `reasoning_content`；覆盖 `[output] thinking = true` |
| `--metadata-output` | 无 | 仅 JSON：输出汇总 `usage`；覆盖 `[output] metadata`；在纯文本与 JSONL 输出下退出 2 |
| `--no-metadata-output` | 无 | 不输出汇总 `usage`；覆盖 `[output] metadata = true` |
| `--tool-output <mode>` | 无 | 工具输出：`off`（默认）/ `call_only` / `all`；覆盖 `[output] tools` |
| `--print-request` | 无 | 打印当前上下文对应的请求（端点、打码请求头、格式化 JSON 请求体）并以 0 退出；只读、不联网 |
| `--dry-run` | 无 | 打印模拟运行的首个请求（包含本次运行的输入）并以 0 退出；不写文件、不联网 |
| `--tools` | 无 | 开启 shell 工具调用；覆盖 `[runtime] enable_tools = false` |
| `--no-tools` | `-nt` | 关闭 shell 工具调用（纯文本聊天）：省略 `tools`/`tool_choice`，不执行命令，一轮后结束 |
| `--save` | 无 | 把本次运行的消息与修复写入上下文文件（默认）；覆盖 `[runtime] save_context = false` |
| `--no-save` | 无 | 运行一个不写入上下文文件的临时轮次（仅内存快照）；覆盖 `[runtime] save_context = true` |
| `--color <mode>` | 无 | 终端颜色：`auto`（默认，按流 TTY/`NO_COLOR`/`TERM`）、`always`、`never`；JSON stdout 永不着色 |
| `--help` | `-h` | 打印完整帮助并以 0 退出 |
| `MESSAGE...` | — | 位置输入，语义与 `--input` 相同；与 `--init` 同用时为系统提示词（文本或已存在文件路径） |

短选项只给常用参数：`-c`、`-f`、`-s`、`-i`、`-nt`、`-v`、`-h`（`-nt` 在解析前映射为 `--no-tools`）；`--format`、`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output`、`--tools`、`--save`/`--no-save`、`--input`、`--obfuscate-key`、`--print-request`、`--dry-run` 和 `--color` 没有短选项。`--help` 按用户意图对选项分组：Conversation（`MESSAGE...`、`-c`、`--input`、`--tools`/`--no-tools`、`--save`/`--no-save`）、Setup（`-f`、`-i`、`--obfuscate-key`）、Output（`--format`、`-s`/`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output`、`--color`）、Preview（`--print-request`、`--dry-run`）、Info（`-v`、`-h`）。帮助文本由内部选项表生成，采用 Unix 双列风格：说明从最长选项之后两列的统一列开始，按 `COLUMNS`（默认 80）给出的终端宽度折行，续行与说明对齐；终端过窄时，说明列收窄到一半宽度，过长的选项单独占一行并缩进其说明。仅长形式的成对开关显示为 `--[no-]x`，作为 `--x`/`--no-x` 的简写（二选一，不要同时给出）；带短别名的成对开关保留显式形式，如 `-s, --stream / --no-stream`。

`--input "hi"` 等价于 `"hi"`；作为位置参数且是已存在文件路径时按文件读取。选项可以出现在 MESSAGE 之前或之后；当消息以 `-` 开头时，用 `--` 结束选项解析。

## 冲突与覆盖

**覆盖语义：** 每个输出/工具选项在命令行上都是三态的。若给出 CLI 参数，它会在**两个方向**上覆盖配置值（`--no-stream` 关闭 `[output] stream = true`，`--format text` 关闭 `[output] format = "json"`，`--tools` 开启 `[runtime] enable_tools = false`，`--no-save` 关闭 `[runtime] save_context = true`）；两边都没给时采用配置值。同一对的正反两侧同时给出（`--stream --no-stream`、`--thinking-output --no-thinking-output`、`--metadata-output --no-metadata-output`、`--tools --no-tools`、`--save --no-save`）是用法错误。

冲突会以退出码 2 退出，不创建/修改文件，打印首行错误，并在 stderr 附上一条暗色提示 `Try 'gish --help' for usage.`。

| 选项 | 不能与以下选项组合 | 允许与以下选项组合 |
|---|---|---|
| `--init` | `--input`、`--format`、`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output`、`--tools`/`--no-tools`、`--save`/`--no-save`、`--version`、`--obfuscate-key`、`--print-request`、`--dry-run` | `-c`、`-f`、`--color`、位置提示词参数、stdin |
| `--obfuscate-key` | `--init`、`--version`、`--input`、`--format`、`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output`、`--tools`/`--no-tools`、`--save`/`--no-save`、位置参数、`--print-request`、`--dry-run` | `-c`、`-f`、`--color` |
| `--version` | `--init`、`--obfuscate-key`、`--format`、`--stream`/`--no-stream`、`--print-request`、`--dry-run`（其他运行选项被忽略） | `--color` 等（被忽略） |
| `--format <text\|json\|jsonl>` | `--init`、`--version`、`--obfuscate-key`、`--print-request`、`--dry-run`；`--format json`/`jsonl` 加生效的流式（`--stream` 或 `[output] stream = true`）在运行时出错（`streaming output cannot be combined with JSON output`） | 其他任何运行选项（`--stream` + `json`/`jsonl` 除外） |
| `--stream` / `--no-stream` | 彼此；`--init`、`--version`、`--obfuscate-key`、`--print-request`、`--dry-run`；生效的 `json`/`jsonl` 格式（`--format json`/`jsonl` 或 `[output] format = "json"`/`"jsonl"` → `streaming output cannot be combined with JSON output`） | `-c`、`-f`、`--color`、`--tools`/`--no-tools`、`--tool-output`、`--thinking-output`/`--no-thinking-output`、输入选项（注意 `--metadata-output` 需要 `json`，因此在纯文本/`jsonl` 输出下与流式同用会出错） |
| `--thinking-output` / `--no-thinking-output` | 彼此；`--init`、`--version`、`--obfuscate-key`、`--print-request`、`--dry-run` | 其他所有运行选项 |
| `--metadata-output` / `--no-metadata-output` | 彼此；`--init`、`--version`、`--obfuscate-key`、`--print-request`、`--dry-run`；`--metadata-output` 要求生效的 `json` 输出（`--format json` 或 `[output] format = "json"`），否则退出 2 | JSON 输出相关设置 |
| `--tool-output <mode>` | `--init`、`--version`、`--obfuscate-key`、`--print-request`、`--dry-run` | 其他所有运行选项 |
| `--tools` / `--no-tools` | 彼此；`--init`、`--obfuscate-key` | `--version`（忽略）、预览、所有运行/输出选项 |
| `--save` / `--no-save` | 彼此；`--init`、`--obfuscate-key` | `--version`（忽略）、预览（无效果——它们从不写文件）、所有运行/输出选项 |
| `--print-request` | `--init`、`--version`、`--obfuscate-key`、`--format`、`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output`、`--input`、位置 `MESSAGE`、`--dry-run` | `-c`、`-f`、`--tools`/`--no-tools`、`--color` |
| `--dry-run` | `--init`、`--version`、`--obfuscate-key`、`--format`、`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output`、`--print-request` | `-c`、`-f`、`--tools`/`--no-tools`、`--color`、`--input`/位置参数/stdin |

参数解析错误（未知选项、非法值）遵循同样的模式：首行错误加暗色提示，错误行会遵循 `--color`。

## 输入处理

来源：`--input <value>`、位置 `MESSAGE...`、非终端 stdin（空 stdin 不算输入）——必须恰好选一种；提供多种以退出码 2 退出。使用 `--init` 时，位置参数和 stdin 用于解析系统提示词（规则相同；`--input` 不可用）。识别到的输入会包装成 `{"role":"user","content":"..."}`，并在 `api_key` 和 `base_url`/`model` 检查通过后追加到上下文文件末尾（追加而非替换）；配合 `--no-save` / `[runtime] save_context = false` 时只保留在内存中，文件完全不写入（也不做修复）。

三种都未提供时：如果 JSONL 最后一行是 `role:"user"`，就作为待处理输入运行；否则在 stderr 打印提示并以 0 退出（纯文本与 JSONL 的 stdout 为空；JSON 输出 `{"messages":[]}`，带 metadata 时为 `{"messages":[],"usage":null}`）。

## 初始化（`--init`）

`gish --init` 创建上下文模板（默认 `gish.jsonl`，`-c` 可改；已存在 → 退出 2）和配置模板（默认 `gish.toml`，`-f` 可改；已存在则保留并警告，退出 0）；stdout 保持为空。系统提示词来自位置参数（已存在文件读全文，否则字面文本，多个参数用空格连接）或管道 stdin（空 stdin 忽略），都没有时使用内置提示词；同时给出两种来源退出 2。

模板内容：`[provider]` 只有三个必要字段，生效且为空（`api_key`、`base_url`、`model`）；`[runtime]`/`[output]`/`[repair]` 显式列出 gish 默认值并带行尾说明（包括 `stream = false`）；探测到的绝对 shell 路径会填入。厂商专属可选字段位于 `templates/providers/`。成功提示以简短的 `(see \`gish --help\`)` 结尾；不打印完整帮助。

## 预览模式

- **`--print-request`**：打印 `POST <url>`、打码后的请求头（`Authorization: Bearer ***` 或 `Bearer <unset>`）、一个空行，以及当前上下文的格式化 JSON 请求体，然后以 0 退出。只读：以禁用修复的方式加载上下文（需要修复的上下文报错，退出 1），从不写入/修复/持久化 shell 或 api_key，不发送请求。缺失 `base_url`（除非设置了 `endpoint`）或 `model` 退出 2；允许未设置 `api_key`。只展示当前上下文（无输入，仅首轮）；`stream` 反映 `[output] stream`。
- **`--dry-run`**：输出格式相同，但模拟一次真实运行的首个请求：接受输入（`--input`/位置参数/stdin；多来源退出 2）并在内存中把它追加到预览的 `messages`；只在内存中应用 `[repair]` 修复（打印警告，文件不动）；从不写入/修复/持久化 shell 或 api_key；允许未设置 `api_key`；忽略 `[output]` 设置；无输入且无待处理 user 时打印无待处理输入提示并以 0 退出；只展示首轮。`stream` 反映 `[output] stream`。

## 输出与诊断

- **stdout** 只输出用户选择的内容：默认是模型的最终回答（纯文本）；配合 `--tool-output`/`--thinking-output` 时按事件顺序输出命令/模型可见结果/推理；`--format json` 在结束时打印一份 JSON 文档，`--format jsonl` 每行打印一个 JSON 对象（见 [json.md](json.md)）；`--stream` 增量打印纯文本。
- **stderr** 承载全部诊断：警告、上下文修复提示、错误、状态提示、建议；**即使在 JSON/JSONL 模式下错误也只在 stderr**，绝不污染 stdout。
- 纯文本按事件顺序输出（工具调用/结果/思考）；使用 `--stream` 时，内容/推理以 SSE 增量到达（工具参数缓冲到流结束；中断的流退出 1，不追加部分消息）。结构化输出（`json`/`jsonl`）在结束时打印（达到正整数 `max_turns` 时也一样，带已收集的 messages），且从不流式；出错时结构化 stdout 保持为空。
- 纯文本和 JSONL 从不输出 metadata；`--metadata-output` 只对 `json` 有效。
- 颜色（`color=auto` 按流判断 TTY；重定向/管道流无颜色；`--color=always` 强制，`--color=never` 禁用；JSON stdout 永不着色；参数解析错误遵循 `--color`）：
  - stdout 按内容类型：最终回答默认色；推理暗色；工具结果暗灰（比暗色更深，使推理与工具输出保持可区分）；工具调用（包括解析失败时的原始 arguments）青色。
  - stderr 按诊断严重级（从高到低）：
    1. **错误（红色）**：操作无法继续，非零退出（配置/用法/解析不匹配/解密失败/HTTP 非 2xx 等）。
    2. **警告（黄色）**：可恢复/降级的异常与自动修复提示（上下文修复、system 被修改、被忽略的多余 `tool_calls`、写回失败等）；警告不总是退出 0——达到 `max_turns` 会警告并退出 3。
    3. **通知/状态（默认色）**：正常结果与确认（`created ...`、`obfuscated api_key ...`、`already obfuscated; unchanged`、`no pending user input`）。
    4. **提示/细节（暗色）**：附在错误或警告后的补充信息（`Try 'gish --help' for usage.`、`last tool result`）。
  - 边界：致命冲突是错误（例如 `--init` 目标上下文已存在，退出 2），可容忍项是警告（例如 `--init` 配置模板已存在，退出 0）；工具执行失败（非零退出、非法参数、spawn 失败）是模型可见的工具结果（`gish: ...` + `[exit: -1]`，暗灰），不是 gish 的 stderr 错误。
- 完整帮助只由 `-h`/`--help` 打印；用法错误打印错误行加一条暗色提示；`--init` 的成功提示只包含 `(see \`gish --help\`)`。

## 退出码

| 退出码 | 含义 |
|---|---|
| 0 | 成功：模型返回最终文本、`--init`、`--obfuscate-key`、`--version`、`--help`、`--print-request`、`--dry-run`，或无待处理输入 |
| 1 | 运行时错误：I/O、修复关闭时的上下文解析/修复错误、provider 解析/传输失败、流中断 |
| 2 | 配置/用法错误：缺 `api_key`/`base_url`/`model`、配置缺失/非法、上下文文件缺失、多输入来源、选项冲突、`--init` 目标已存在或多系统提示词来源、`--metadata-output` 配非 `json` 输出、结构化输出+流式、非法/无法解密的混淆 key、对需要修复的上下文执行 `--print-request` 等 |
| 3 | 达到 `[runtime] max_turns` 且未得到纯文本回答（默认 1024；设 `max_turns = 0` 为无限） |
| 4 | provider 返回非 2xx HTTP |

## 关键错误消息

- `gish: api_key not set in config`
- `gish: base_url not set in config` / `gish: model not set in config`（必填；设置 `endpoint` 时可省略 `base_url`；无厂商默认值；空字符串视为未设置）
- `gish: streaming output cannot be combined with JSON output`
- `gish: --metadata-output requires JSON output (--format json or [output] format = "json")`
- `gish: <option> cannot be combined with --<option>`（选项冲突以及对立的参数对，如 `--stream` 与 `--no-stream`）
- `gish: invalid configuration: <reason>`
- `gish: context file not found: <path>; run \`gish --init\` (or \`gish --init --context <path>\`) first`
- `gish: multiple input sources provided; provide exactly one of --input, positional argument, or stdin`
- `gish: multiple system prompt sources provided; provide positional text/file or stdin, not both`
- `gish: malformed obfuscated api_key ...` / `gish: api_key cannot be decrypted on this machine ...`（退出 2）
- `gish: line N: invalid JSON line (...); repair.invalid_lines is false` / `gish: broken tool pairing (...); repair.tool_pairing is false`（退出 1，文件不动）
- `gish: multiple tool_calls returned; only the first is executed`
- `gish: tool_calls returned but tools are disabled; ignoring them`
- `gish: tools are disabled but the context contains tool messages; providers may reject them`
- `gish: MAX_TURNS reached without final answer`（达到 `max_turns` 时，默认 1024；`0` = 无限；退出 3）
- 用法错误会附上暗色提示 `Try 'gish --help' for usage.`；`--init` 提示以 `(see \`gish --help\`)` 结尾。
