# gish 使用指南

一份完整教程：读完本文就足以学会使用 gish。精确契约与边界规则见各专题文档 [cli.md](cli.md)、[config.md](config.md)、[context.md](context.md)、[shell.md](shell.md)、[json.md](json.md)；限制与注意事项见 [limitations.md](limitations.md)。

## 1. 心智模型

gish 是一条一次性命令，而不是常驻的聊天程序：

```text
gish.jsonl ──► 读取整个文件作为对话历史
               ├─ 追加本次运行的 user 消息（可选）
               ├─ 调用模型；模型可以调用唯一的工具：shell
               ├─ 把 assistant 与 tool 消息追加回 gish.jsonl
               └─ 打印请求的输出并退出
```

- 唯一持久状态是上下文 JSONL 文件（默认 `gish.jsonl`，`-c/--context` 可改）；一个上下文文件就是一个会话/agent，可随时编辑、删除、备份，没有隐藏状态。
- 模型只有 `shell` 工具；它的定义硬编码在二进制中，因此编辑 JSONL 无法改变模型的能力边界。
- stdout 只打印用户选择的内容；stderr 打印全部诊断（错误、警告、提示、建议）。

## 2. 安装

- crates.io：`cargo install gish-agent`（包 `gish-agent`，二进制 `gish`）。
- GitHub Releases：下载对应平台的压缩包，解压后把 `gish`（Windows 为 `gish.exe`）放到 `PATH`。
- 源码：`cargo build --release` 生成 `target/release/gish`（Windows 为 `gish.exe`）。
- 检查：`gish --version` 或 `gish -v` 打印 `gish <version>`。

## 3. CLI 总览

```text
gish [OPTIONS] [MESSAGE...]
gish --init [OPTIONS] [PROMPT...]
gish --obfuscate-key [OPTIONS]
gish --version
gish --help
```

### 3.1 选项

| 选项 | 简写 | 用途 |
|---|---|---|
| `--context <path>` | `-c` | 上下文 JSONL 路径（默认 `gish.jsonl`） |
| `--config <path>` | `-f` | 显式 TOML 配置文件；只用内置默认值 + 该文件，不做默认查找 |
| `--input <value>` | 无 | 一条输入：已存在文件路径则读全文，否则按字面文本 |
| `--init` | `-i` | 创建上下文与配置模板后退出；位置参数或 stdin 可提供系统提示词 |
| `--obfuscate-key` | 无 | 只把配置中的明文 `api_key` 混淆并写回来源文件，然后退出 |
| `--version` | `-v` | 打印版本并退出 |
| `--format <text\|json\|jsonl>` | 无 | 输出格式：`text`（默认）、`json` 或 `jsonl`（覆盖 `[output] format`） |
| `--stream` / `--no-stream` | `-s` | 增量流式输出纯文本 / 强制非流式（覆盖 `[output] stream`） |
| `--tool-output <mode>` | 无 | `off`（默认）/ `call_only` / `all`；覆盖 `[output] tools` |
| `--thinking-output` / `--no-thinking-output` | 无 | 输出中包含 / 排除模型 `reasoning_content`（覆盖 `[output] thinking`） |
| `--metadata-output` / `--no-metadata-output` | 无 | 仅 JSON：包含 / 排除汇总 `usage`（覆盖 `[output] metadata`）；纯文本与 JSONL 输出下 `--metadata-output` 以退出码 2 报错 |
| `--print-request` | 无 | 打印 gish 针对当前上下文将发送的请求并退出；只读、不联网 |
| `--dry-run` | 无 | 模拟**包含本次运行输入**的首个请求并打印；不写文件、不联网 |
| `--tools` / `--no-tools` | `-nt` | 开启 / 关闭 shell 工具，关闭后退化为纯文本聊天；覆盖 `[runtime] enable_tools` |
| `--save` / `--no-save` | 无 | 把 / 不把本次运行的消息与修复写入上下文文件（覆盖 `[runtime] save_context`）；`--no-save` 把一切留在内存中 |
| `--color <mode>` | 无 | `auto`（默认）/ `always` / `never` |
| `--help` | `-h` | 打印完整帮助并退出 |
| `MESSAGE...` | — | 位置输入，与 `--input` 相同；与 `--init` 同用时为系统提示词文本或文件 |

选项可以写在消息之前或之后；当消息以 `-` 开头时，用 `--` 结束选项解析。

`--help` 按用户意图对选项分组：Conversation（`MESSAGE...`、`-c`、`--input`、`--tools`/`--no-tools`、`--save`/`--no-save`）、Setup（`-f`、`-i`、`--obfuscate-key`）、Output（`--format`、`-s`/`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output`、`--color`）、Preview（`--print-request`、`--dry-run`）、Info（`-v`、`-h`）。帮助文本按 `COLUMNS`（默认 80）折行，说明从最长选项之后两列对齐（Unix 风格列布局），仅长形式的成对开关显示为 `--[no-]x`（`--x`/`--no-x` 的简写；二选一，不要同时给出）。

### 3.2 冲突规则与错误输出

相互冲突的组合会以退出码 2 退出，不创建/修改文件，打印首行错误，并附上一条暗色提示 `Try 'gish --help' for usage.`（不会自动打印完整帮助）。

每个输出/工具选项都是**三态 CLI 覆盖**：指定时在两个方向上覆盖配置值；省略时采用配置值。

- **对立参数对**（`--stream --no-stream`、`--thinking-output --no-thinking-output`、`--metadata-output --no-metadata-output`、`--tools --no-tools`）是用法错误。
- **`--init`** 不能与 `--input`、`--format`、`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output`、`--tools`/`--no-tools`、`--save`/`--no-save`、`--version`、`--obfuscate-key`、`--print-request`、`--dry-run` 同用；允许 `-c`、`-f`、`--color`、位置提示词参数和 stdin。
- **`--obfuscate-key`** 不能与 `--init`、`--version`、`--input`、`--format`、`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output`、`--tools`/`--no-tools`、`--save`/`--no-save`、位置参数、`--print-request`、`--dry-run` 同用；允许 `-c`、`-f`、`--color`。
- **`--version`** 不能与 `--init`、`--obfuscate-key`、`--format`、`--stream`/`--no-stream`、`--print-request`、`--dry-run` 同用；其他运行选项会被忽略，因为版本打印后即退出。
- **`--format`** 不能与 `--init`、`--version`、`--obfuscate-key`、`--print-request`、`--dry-run` 同用；生效的结构化输出（`json`/`jsonl`）加生效的流式（`--stream` 或 `[output] stream = true`）在运行时会被拒绝（`gish: streaming output cannot be combined with JSON output`）。
- **`--stream`/`--no-stream`** 与 `--init`、`--version`、`--obfuscate-key`、`--print-request`、`--dry-run` 冲突，也与生效的结构化输出（`--format json`/`jsonl` 或 `[output] format = "json"`/`"jsonl"`）冲突。允许 `--tool-output`、`--thinking-output`/`--no-thinking-output`、`--tools`/`--no-tools`、`-c`、`-f`、`--color` 以及输入来源。
- **`--print-request`** 不能与 `--init`、`--version`、`--obfuscate-key`、`--format`、`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output`、`--input`、位置 `MESSAGE`、`--dry-run` 同用；允许 `-c`、`-f`、`--tools`/`--no-tools`、`--color`。
- **`--dry-run`** 不能与 `--init`、`--version`、`--obfuscate-key`、`--format`、`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output`、`--print-request` 同用；允许 `-c`、`-f`、`--tools`/`--no-tools`、`--color` 以及输入来源（`--input`/位置参数/stdin）。
- **`--save` / `--no-save`** 覆盖 `[runtime] save_context`（`--no-save` = 运行时不写入上下文文件；输出格式不受影响）；它们彼此冲突，也与 `--init`、`--obfuscate-key` 冲突，与预览同用时无效果（`--print-request`/`--dry-run` 从不写文件）。
- **`--metadata-output`** 要求生效的 `json` 输出（`--format json` 或 `[output] format = "json"`）；纯文本与 JSONL 输出会以退出码 2 报错（`--metadata-output requires JSON output (--format json or [output] format = "json")`）。
- 参数解析错误（未知选项、非法值）同样打印错误行加同一条单行提示，错误行会遵循 `--color`。

## 4. 初始化：`--init`

`gish --init` 创建上下文文件（默认 `gish.jsonl`，`-c` 可改）和配置模板（默认 `gish.toml`，`-f` 可改）；stdout 为空，stderr 打印创建结果和后续步骤，并以 `(see \`gish --help\`)` 结尾：

- 上下文已存在：退出 2，不覆盖。
- 配置模板已存在：保留原文件，打印黄色警告，退出 0，仍打印后续步骤提示。
- 系统提示词来源（与常规输入规则相同，三选一）：
  1. 位置参数：`gish --init prompt.txt` 会完整读取已存在的文件（去掉开头 UTF-8 BOM）；`gish --init "You are ..."` 会把多个参数用空格连接作为字面文本；不存在的路径按字面文本处理。
  2. 管道 stdin：`echo "You are ..." | gish --init`（空 stdin 不算）。
  3. 都未提供：使用内置的、与工具无关的极简默认提示词。
- 同时提供位置参数和 stdin：退出 2，不创建任何文件。
- 生成的上下文只包含一条 system 消息，可自由编辑。配置模板：
  - `[provider]` 只包含三个必要字段，且为生效的空值：`api_key = ""`、`base_url = ""`、`model = ""`（运行前先填写；空值视为未设置，因此模板可以解析，但在设置 `base_url`/`model` 之前运行会退出 2）；
  - `[runtime]`、`[output]`、`[repair]` 显式列出 gish 的默认值并带行尾说明，包括 `stream = false`，以及自动探测到的绝对 `shell` 路径；
  - 厂商专属的可选字段不在模板中；请从 `templates/providers/<vendor>.toml` 复制（每个文件都链接官方文档与验证日期），或运行 `gish -f templates/providers/<vendor>.toml`。

## 5. 输入方式（运行任务）

### 5.1 三种来源（选一种）

1. **位置参数 `MESSAGE...`**：多个参数用空格连接；结果如果是已存在的文件路径，则读取整个文件，否则按字面文本。
2. **`--input <value>`**：规则与位置参数相同，没有短选项。`gish --input "hi"` 等价于 `gish "hi"`。
3. **管道/重定向 stdin**：stdin 不是终端时读取全部内容；空 stdin 不算输入。

提供多种来源（例如位置参数 + stdin、`--input` + 位置参数）会以退出码 2 退出；不合并、不猜测。

### 5.2 追加语义与待处理输入

- 识别到的输入会包装成 `{"role":"user","content":"..."}` 并**追加**（而非替换）到上下文文件，然后 gish 开始运行。配合 `--no-save` / `save_context = false` 时，消息只留在内存中，文件完全不写入。
- 三种来源都没有时：如果 JSONL 最后一行是 `role: "user"`，就把它作为待处理输入运行；否则在 stderr 打印 `gish: no pending user input...` 并以 0 退出（纯文本与 JSONL 的 stdout 为空；JSON 输出 `{"messages":[]}`，带 metadata 时输出 `{"messages":[],"usage":null}`）。这条路径不需要 `api_key`。
- 如果想发送与当前目录中已有文件名完全相同的字面文本，请用管道 stdin，或手动追加一行 JSONL。
- 顺序说明：对于显式输入，gish 会在追加 user 行**之前**检查 `api_key` 和 `base_url`/`model`（检查失败时文件保持不动）；待处理输入路径则先加载上下文（可能触发修复），再检查它们。

## 6. 配置与 API Key

完整字段、模板和规则见 [config.md](config.md)。

### 6.1 查找与分层

- 使用 `-f/--config <path>`：内置默认值 + 该文件；文件必须存在且合法，不读取任何默认配置。
- 未使用 `-f` 时，从低到高叠加：内置默认值（只有 runtime/output/repair；`base_url`/`model` 无厂商默认值）→ 用户 `$XDG_CONFIG_HOME/gish/config.toml`（否则 `~/.config/gish/config.toml`；Windows 回退 `%USERPROFILE%\.config\gish\config.toml`）→ 项目 `gish.toml`（从 cwd 向上查找，直到包含 `.git` 的目录或文件系统根）。缺失的文件静默忽略。
- **每个键独立继承与覆盖**；上层只修改它实际设置的键。没有整表替换。要点：
  - 标量 `[provider]` 字符串（`api_key`、`base_url`、`model`、`endpoint`）和 `[runtime] shell`：空字符串解析为“未设置”，保留下层值（不能用 `""` 清空继承值；请编辑下层或使用 `-f`）；
  - 布尔值（`enable_tools`、`obfuscate_api_key`、`save_context`、`metadata`、`thinking`、`stream`、`invalid_lines`、`tool_pairing`）和 `max_turns`：`false` / `0` 是真正的值，会覆盖下层（`max_turns = 0` 表示无限）；
  - `headers` 按头名称合并；透传键按顶层键合并，整体浅替换（嵌套对象整体替换）；无法删除继承来的映射项；
  - CLI 覆盖是三态的，可在两个方向上覆盖配置：`--format`、`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output`、`--tools`/`--no-tools`、`--save`/`--no-save`、`--color`；对立参数对是用法错误。
- `[runtime]`/`[output]`/`[repair]` 中的未知键、未知 section 或非法值以退出码 2 退出；未知的 `[provider]` 键是透传。旧版 `.gish.toml` 不再识别。

### 6.2 四张配置表

```toml
[provider]
api_key = "sk-..."          # 必填；缺失/空 -> 退出 2；可能以 gish-enc:... 形式存储
base_url = "https://api.deepseek.com"   # 未设置 endpoint 时必填；API 基础 URL
model = "deepseek-flash"    # 必填；模型名称（无内置厂商默认值）
# endpoint = "https://host/v1/chat/completions"   # 可选：完整 URL 覆盖（优先于 base_url）
# [provider] 中的任何其他键都会原样透传进请求体
# （例如 reasoning_effort = "high"、max_tokens = 4096、thinking = { type = "enabled" }、
#  enable_thinking = true、temperature = 0.7）；额外请求头用 headers = { "X-Custom" = "value" }。

[runtime]
shell = "C:\\...\\powershell.exe"  # 可选：路径或 PATH 名称；未设置时自动探测并写回
max_turns = 1024            # 每次运行最大请求数（默认 1024）；0 = 无限
max_tool_result_chars = 20000 # 单条工具结果最多保留的字符数（默认）；0 = 无限
obfuscate_api_key = true    # 自动混淆明文 api_key 并写回
enable_tools = true         # false = 省略 tools，不运行工具（纯文本聊天）
save_context = true         # false = 不把本次运行的消息或修复写入上下文文件

[output]
format = "text"             # text | json | jsonl
metadata = false            # 仅 JSON：汇总 usage
tools = "off"               # off | call_only | all
thinking = false            # 输出 reasoning_content
stream = false              # 流式输出纯文本（不与 json/jsonl 输出同用）
color = "auto"              # auto | always | never

[repair]
invalid_lines = true        # 删除第 1 行之后的非法 JSON 行并写回
tool_pairing = true         # 删除未配对的 tool / tool_calls 消息并写回
```

- `api_key` / `base_url` / `model`：只从配置读取；`api_key` **没有环境变量**回退，没有 `--api-key`，也从不写入 stdout/JSONL/日志。缺失 `api_key` 退出 2（`api_key not set in config`）；当运行将要发送请求时，缺失 `base_url`（除非设置了 `endpoint`）或 `model` 退出 2（`base_url not set in config` / `model not set in config`）；无待处理输入时不需要它们，仍以 0 退出。
- `endpoint`：可选的完整 chat-completions URL，优先于 `base_url`。否则 URL 为 `{base_url}/chat/completions`；`base_url` 上的 query string 会被保留（`https://host/v1?api-version=1` → `https://host/v1/chat/completions?api-version=1`）。
- `shell`：绝对/相对路径或 PATH 名称；支持 bash/zsh/sh/dash/ksh/fish/ash（`-c`）、pwsh、powershell（5.1 UTF-8 兼容层）、cmd；未知/缺失退出 2。当存在配置文件来源时，解析出的绝对路径会写回最高优先级的现有配置文件的 `[runtime] shell`（项目优先于用户，或 `--config` 文件；保留其他行与注释），后续运行跳过探测；工具描述中显示 `Current shell: <path> (<type>).`。
- `max_turns`：默认 `1024`；达到上限时停止请求并以退出码 3 退出；`0` = 无限（见 10.5 节）。
- `max_tool_result_chars`：默认 `20000`；用中间截断（前后等长）限制模型可见的工具结果；`0` 关闭截断。发生截断时仍会附上完整输出的路径。
- `enable_tools = false` 等同于 `-nt/--no-tools`（仅本次运行覆盖为 false）。
- `save_context`：默认 `true`；`false`（或 `--no-save`）用于不想被记住的临时一轮：它基于内存快照运行，上下文文件不写入（不追加 user、不追加 assistant/tool、不做修复写回），下一次运行从不变的文件开始。配置侧写回（api_key 混淆、shell 路径）仍会发生。输出格式从不影响写回。
- 厂商透传：任何未识别的 `[provider]` 键都会原样发送到请求体顶层；用户写入的 gish 持有键（`messages`、`tools`、`tool_choice`、`stream`）会被警告并忽略；`stream_options` 在未流式时透传并警告（启用流式时抑制该警告）。`headers = { "X-Custom" = "value" }` 添加 HTTP 头；`Authorization`/`Content-Type` 由 gish 管理，用户值会被警告并忽略。没有 JSON `null`/删除语法，配置解析器只支持 TOML 子集（单行字符串/布尔/数字/数组/内联表；不支持单引号/多行字符串、日期、`nan`/`inf`、点号键、嵌套 section、重复键）。
- 模型名称：没有默认值；请根据厂商文档设置 `model`。`reasoning_effort`、`max_tokens`、`thinking`、`enable_thinking`、`temperature` 等都是普通透传字段，存在时原样发送，不存在时省略（厂商自己映射取值，例如 DeepSeek 的 `minimal→low`、`medium→high`、`ultra→max`）。可从 `templates/providers/<vendor>.toml` 开始。
- 不在配置中的常量：`DEFAULT_TIMEOUT_S=600`、`MAX_TIMEOUT_S=3600`、provider 全局 HTTP 超时 600s、工具 schema。

### 6.3 API Key 与混淆

- `api_key` 只从配置读取：无环境变量（忽略 `DEEPSEEK_API_KEY`），无 `--api-key`，从不写入 stdout/JSONL/日志；缺失时退出 2，不发送请求。
- 明文 key 配合 `[runtime] obfuscate_api_key = true`：在请求前混淆并写回**提供该 key 的配置文件**（只替换 `api_key` 行，保留行内注释，其他行不变）；本次运行仍使用明文。前缀格式 `gish-enc:<salt>:<base64url>`：`salt` 是 Unix 纳秒时间戳，`seed = SHA256(machine_id || salt)`，密钥流块为 `SHA256(seed || counter_be_u64)`，截取到明文长度后逐字节 XOR；`machine_id` 来自 `machine-uid`。
- 以 `gish-enc:` 开头的值在使用前总会被解密（即使开关为 false，也不会转回明文）；前缀格式非法或解密失败退出 2。
- 混淆后的 key 只能在创建它的机器上解密；换机器/重装后需重新输入明文（`obfuscate_api_key = false` 只禁用写回，无法解密已有密文）。若解密得到的是有效 UTF-8 乱码，可能表现为 API HTTP 401（退出 4）。这可以防止肩窥/误提交；**它不是加密**。
- 运行时无法读取 `machine_id`：跳过写回并给出黄色警告，用明文运行；显式 `--obfuscate-key` 则退出 2。
- 手动操作：`gish --obfuscate-key` 读取解析后的配置；明文 key 被混淆写回并以 0 退出（忽略 `obfuscate_api_key=false`）；已混淆的 key 在本地校验后保留，退出 0；缺 key 或解密失败退出 2；写回失败退出 1。
- 写回失败（只读文件等）只在 stderr 警告并继续本次运行（显式 `--obfuscate-key` 除外，它退出 1）。

## 7. 上下文 JSONL 规范与编辑

完整格式与修复规则见 [context.md](context.md)。

### 7.1 文件结构

- 第 1 行必须是带 `role: "system"` 的 JSON 对象；`--init` 写入与工具无关的极简默认提示词，用户可自由替换/编辑。
- 第 2..N 行按时间顺序追加 `user` / `assistant` / `tool` 消息；gish 按文件顺序原样作为请求的 `messages` 发送。
- 第 1 行之后的 `role: "system"` 会被忽略并在 stderr 警告（该行保留）；空行忽略。
- 字段：`user` 需要 `content`；普通 assistant 有 `content` 和可选的 `reasoning_content`；带工具调用的 assistant 有 `content: null` + `tool_calls`（每项含 `id`、`type: "function"`、`function.name`、`function.arguments` 字符串）+ 可选的 `reasoning_content`；`tool` 需要 `tool_call_id` 和 `content`（合并后的 shell 输出 + 状态行）。
- 模型返回的 `reasoning_content` 必须原样保存并在后续请求中回放（DeepSeek 带 `tools` 时的硬性要求，否则 HTTP 400）；序列化时缺失的 `reasoning_content` 会省略，而 `content` 总是存在（工具调用时为 `null`）。
- 消息上或 `tool_calls`/`function` 中的未知厂商字段（例如豆包 `encrypted_content`）会原样保留在 JSONL 中并在后续请求回放；gish 从不解释它们。它们也会出现在产生它们的运行对应的 JSON 输出中。

### 7.2 手动管理与续接

- 继续对话：在同一上下文上用新输入再次运行；或手动追加 `{"role":"user","content":"..."}` 后运行（末尾待处理 user）。
- 删除失败的一轮：整组删除 `assistant(tool_calls)` + 对应的 `tool` 消息再继续；只删一半会被自动修复（关闭修复时报错）。
- 修改 system：第 1 行写什么就是什么；如果运行期间被修改（例如模型通过 shell），gish 会在结束时于 stderr 警告 `gish: system message was modified during this run; review the context file`，但不还原也不阻止；下一次运行会使用修改后的 system。
- 你可以用 git 管理上下文文件、用脚本批量编辑等（缺失的上下文文件不会自动创建；使用 `--init` 或手动创建）。

### 7.3 自动修复（`[repair]`）

在加载时（运行开始以及循环每次重载），默认会执行确定性修复并**原子写回**，每个改动在 stderr 打印一条警告：

| 情况 | 默认处理（开关为 true） |
|---|---|
| 第 1 行缺失/非法/不是 system | 报错，退出 1，文件不动 |
| 第 1 行之后的非法 JSON / 无法解析的行 | 删除该行并写回；警告 `line N: removed invalid JSON line (...)` |
| 孤儿 `tool` 消息（前面没有包含该 id 的 assistant `tool_calls`） | 删除该 tool 行；警告 `line N: dropped orphan tool message (...)` |
| assistant `tool_call` 没有匹配的 `tool` 响应 | 删除该 tool_call（如果 assistant 随后没有 tool_calls：content 非空则保留为纯文本，否则删除该行）；警告 |
| 多个 `tool_calls` 只有部分匹配 | 保留匹配的调用和 tool 消息，删除其余 |
| 未知 `role` 或其他不确定项 | 不修复/删除；原样发给 API（API 拒绝则退出 4） |
| 完整配对 / 正常行 | 文件不动（保留原始文本/格式） |

- `invalid_lines = false`：第 1 行之后的非法 JSON 行不会被删除；带行号报错并退出 1，文件不动，不发送 API 请求。
- `tool_pairing = false`：任何配对问题都不会被删除；列出所有问题行并退出 1，文件不动，不发送 API 请求。
- 忽略非首行 `system` 不属于修复开关范围；修复是幂等的。

## 8. 预览：`--print-request` 与 `--dry-run`

两者都向 stdout 打印相同格式并以 0 退出：`POST <url>`、打码后的请求头（`Authorization: Bearer ***`，或未设置 key 时的 `Bearer <unset>`）、一个空行，然后格式化的 JSON 请求体。两者都适合在消耗 token 前验证配置合并；都不会发送网络请求。

- **`--print-request`**：预览**当前上下文文件原样**对应的请求。它不接受输入（`--input`/`MESSAGE` 冲突），以禁用修复的方式加载上下文（因此需要修复的上下文会以退出码 1 报错），不写任何内容，不持久化 shell/api_key。缺失 `base_url`/`model` 仍像真实运行一样报错；允许未设置 `api_key`。可以与 `-c`、`-f`、`--no-tools`、`--color` 同用。
- **`--dry-run`**：模拟**一次运行的首个请求，包括本次运行的输入**（`--input`/位置参数/stdin，来源规则相同；多来源退出 2）。它只在内存中应用 `[repair]` 修复（打印警告，文件永不修改），只在内存中把输入追加到预览的 `messages`，从不持久化 shell 或混淆 `api_key`，允许未设置 `api_key`，且从不发送请求。无输入时：如果最后一行是 `user`，预览该待处理输入；否则打印无待处理输入提示并以 0 退出。预览会忽略 `[output]` 设置；只展示首轮（后续轮次取决于模型回复）。可以与 `-c`、`-f`、`--no-tools`、`--color` 以及输入来源同用。

两者都会在预览的 `stream` 字段中体现 `[output] stream`（`--stream` 不能与其中任何一个同用）。

## 9. Shell 工具与循环

完整契约见 [shell.md](shell.md)。

### 9.1 工具参数与行为

- 唯一工具 `shell`：`command`（必填字符串）+ 可选的 `timeout_s`（秒，1..=3600；默认 600）。越界（<1、>3600、非有限值）会在不运行命令的情况下被拒绝，返回工具结果 `gish: timeout_s must be between 1 and 3600 seconds, got {value}; command not run`。
- 每次调用都是全新进程：工作目录继承 gish 的 cwd（`cd` 不持久化），环境变量继承，stdin 指向空设备；stdout 和 stderr 合并。
- 超时会杀死整棵进程树：Unix 进程组 `kill -KILL -pgid`；Windows `taskkill /T /F /PID`。
- 非零退出码是正常结果（模型在最后的状态行看到 `[exit: N, T.Ts]`）；只有参数校验失败或 spawn 失败才返回错误工具结果（`gish: <reason>\n[exit: -1]`）。
- 超过 `[runtime] max_tool_result_chars` 个字符（默认 20,000；`0` 关闭截断）时，输出中间截断为前半 + `\n[gish: output truncated, middle omitted]\n` + 后半；完整输出保存到系统临时目录 `gish-output-<pid>-<nanos>.txt`，路径附在工具结果中（临时文件不会自动清理）。
- 工具结果格式：

```text
<合并后的 stdout+stderr 输出>
[full output: <临时文件路径>]  # 仅在截断时出现
[exit: <code|none>, <time>s]     # 正常完成时的最后一行
[timeout: killed after <N>s]     # 超时，替换状态行
```

没有 `exit_code:`/`stdout:` 头部行；输出为空时只保留状态行。工具级错误统一为 `gish: <reason>\n[exit: -1]`。

### 9.2 shell 解析

- 支持：bash/zsh/sh/dash/ksh/fish/ash（`<shell> -c <command>`）、pwsh（`-NoLogo -NoProfile -NonInteractive -Command`）、PowerShell 5.1（同样参数 + UTF-8/退出码兼容层，命令通过 `GISH_SHELL_COMMAND` + `Invoke-Expression` 传入）、cmd.exe（`/D /C`）。
- `[runtime] shell` 未设置时自动探测：Unix `$SHELL`（回退 PATH 中的 `bash`）；Windows `pwsh` → `powershell.exe` → 系统目录 PowerShell。
- 未知或不存在的 shell 在启动前以退出码 2 退出；解析后的路径会写回生效的配置文件（当存在配置文件来源时）。

### 9.3 循环行为

- 每轮都重载上下文（从磁盘，或保存关闭时的内存快照），并发送 `POST {url}/chat/completions`（或 `endpoint`），携带 `tools=[shell]`、`tool_choice="auto"`、`model`、`messages`、`stream`（除非启用流式否则为 false），以及已配置的透传字段（例如 `reasoning_effort`、`max_tokens`、`thinking`、`temperature`）。
- 纯文本回复：追加 `{"role":"assistant","content":...,"reasoning_content":...}`（连同保留的未知字段）并结束。
- 工具调用：只执行第一个 `tool_calls` 条目（多于一个时在 stderr 警告 `only the first is executed`）；非法 JSON 参数或缺少 `command` 会注入 `gish: invalid tool arguments\n[exit: -1]` 并继续循环。
- 工具禁用（`-nt/--no-tools` 或 `enable_tools=false`）：请求省略 `tools`/`tool_choice`，循环一轮后结束；如果服务端仍返回 `tool_calls`，在 stderr 警告并忽略；如果上下文包含旧的 `tool`/`tool_calls` 消息，启动时警告（文件不动；部分厂商可能拒绝）。
- `max_turns`（默认 1024；0 = 无限）：达到上限时停止请求；stderr 打印最后 tool result 的前 500 字符和 `gish: MAX_TURNS reached without final answer`；退出 3；最后一条 tool result 保留在 JSONL 中；JSON 模式输出已收集的 messages/usage，不追加最终 assistant 文本。
- 结束时重载第 1 行 system 并比较哈希；不一致只警告（使用 `--no-save` 时快照不会受外部修改，因此不会出现警告）。`--no-save` 在轮次之间不重新读取文件，因此模型在运行期间对上下文文件的编辑不会被后续轮次看到。
- Ctrl+C 没有自定义处理：进程按操作系统信号退出；当前轮的 assistant 消息不会被追加；已经打印的流式输出保留；在 Unix 上运行中的 shell 命令（处于自己的进程组）会继续运行。见 [limitations.md](limitations.md#中断ctrlc--sigint)。

## 10. 输出与退出码

### 10.1 stdout / stderr 规则

- stdout 只输出用户选择的内容：默认是模型的最终回答（纯文本）；配合 `--tool-output`/`--thinking-output` 时，按事件顺序实时输出工具命令/模型可见结果/推理；`--format json` 在结束时打印一份 JSON 文档，`--format jsonl` 每行打印一个 JSON 对象（见 [json.md](json.md)）。
- stderr 输出全部诊断：错误、警告、修复提示、状态消息；在 JSON/JSONL 模式下错误也只写 stderr，stdout 保持为空。
- 纯文本和 JSONL 输出永不含 metadata；`--metadata-output` 只对 `json` 输出有效（否则退出 2：`gish: --metadata-output requires JSON output (--format json or [output] format = "json")`）。
- 用法错误打印错误行加一条暗色 `Try 'gish --help' for usage.` 提示；完整帮助只由 `-h/--help` 打印。

### 10.2 纯文本输出控制与流式

- 默认只打印最终回答；`--thinking-output` 输出 `reasoning_content`（暗色）。
- `--tool-output off`（默认）不打印工具信息；`call_only` 打印工具命令（青色，解析失败时输出原始 arguments）；`all` 还会打印模型可见的工具结果（暗灰，与暗色推理有区分；包含状态行/截断标记）。
- 这些开关只影响输出，不影响 shell 执行或 JSONL 持久化；`reasoning_content` 无论是否显示都会始终保存并回放。
- **流式**（`-s/--stream` 或 `[output] stream = true`）：要求纯文本输出（与 `json`/`jsonl` 输出冲突，退出 2）。请求设置 `stream: true`；文本增量到达即打印（开启 `thinking` 时，推理增量先以暗色打印，内容开始前重置样式）。工具调用参数缓冲到流结束，且只执行第一个工具调用；工具调用轮次中的中间 `content` 到达即打印（非流式模式则会抑制）。不请求 `stream_options`/usage。忽略 `stream` 而返回 `application/json` 的厂商按普通非流式回复处理。流被中断会在 stdout 留下部分文本，退出 1，且从不追加部分 assistant 消息。启用流式时会抑制 `stream_options` 警告。

### 10.3 JSON 输出

使用 `--format json` 或 `[output] format = "json"`，正常完成（得到最终回答或达到 `max_turns`）时打印一个紧凑 JSON 对象：

```json
{"messages":[{"role":"assistant","content":"final answer"}],"usage":{"prompt_tokens":100,"completion_tokens":10,"prompt_cache_hit_tokens":60,"prompt_cache_miss_tokens":40}}
```

- `messages` 只包含**本次运行中模型生成的消息**（不含 system/user/历史），每条都是 OpenAI 原生 message 对象：最终 assistant 总是包含（开启 `--thinking-output` 时带 `reasoning_content`）；`tools = "call_only"` 额外加入带 `tool_calls` 的 assistant 消息；`tools = "all"` 还会加入对应的 `tool` 消息（模型可见的截断结果）；只记录实际执行的第一个 tool_call。未知厂商字段原样保留。
- `usage` 仅在 `--metadata-output` 或 `[output] metadata = true` 时出现；汇总所有报告过 usage 的轮次：`prompt_tokens`、`completion_tokens`、`prompt_cache_hit_tokens`、`prompt_cache_miss_tokens`（OpenAI 嵌套 `cached_tokens` 映射为 hit，miss 按总 prompt 减 hit 计算）；从未收到 usage 时为 `null`；从未出现的键会省略。
- 无待处理输入时输出 `{"messages":[]}`（带 metadata 时为 `{"messages":[],"usage":null}`）。
- JSON stdout 永不含 ANSI 颜色；出错时不输出 JSON，只走 stderr。JSON 输出从不流式（见 10.2）。

### 10.3b JSONL 输出

使用 `--format jsonl` 或 `[output] format = "jsonl"`，正常完成时打印与 `json.messages` 相同的过滤后消息集，每行一个紧凑 JSON 对象（无外层包装，无 `usage`；`--metadata-output` 会被拒绝，退出 2）。规则：`user` 消息是输入，从不打印；`tools = "off"` 会成对丢弃 assistant `tool_calls` 对象及其 `tool` 响应（保持工具配对）；`tools = "all"` 两者都保留；`tools = "call_only"` 保持原义（assistant `tool_calls` 不带 `tool` 响应——不保证是合法的独立上下文）；`thinking` 关闭时会剥离 `reasoning_content`，若 assistant 对象因此变空（无 tool_calls、content 为空或 null、无 provider 额外字段）则整个省略（`tool` 对象从不被丢弃）；`--thinking-output` + `--tool-output all` 打印的行与追加到上下文文件中的模型生成行逐字节一致。无待处理输入时打印零行；出错时 stdout 为空；stdout 永不着色、从不流式。见 [json.md](json.md)。

### 10.4 颜色

- `color = "auto"`（默认）：只看对应流是否为终端才上色（重定向/管道流自动关闭；`NO_COLOR` 非空或 `TERM=dumb` 时关闭）；`always` 强制；`never` 关闭；JSON stdout 永不着色；参数解析错误也遵循 `--color`。
- stdout 按内容类型：最终回答默认色；推理暗色；工具结果暗灰（比暗色更深，使推理与工具输出可区分）；工具调用（含原始 arguments）青色。
- stderr 按严重级：错误红色（非零退出），警告黄色（可继续/降级；`max_turns` 警告并退出 3），通知/状态默认色（`created ...`、`obfuscated api_key ...`、`no pending user input...`），提示/细节暗色（`Try 'gish --help' for usage.`、`last tool result: ...`）。
- 工具执行失败是模型可见的工具结果（stdout 暗灰；`gish: ...` + `[exit: -1]`），不是 stderr 错误。

### 10.5 退出码

| 退出码 | 含义 |
|---|---|
| 0 | 成功：得到最终文本、`--init`、`--obfuscate-key`、`--version`、`--help`、`--print-request`、`--dry-run`，或无待处理输入 |
| 1 | 运行时错误：I/O、修复关闭时的 JSONL 解析失败/修复错误、provider 解析/传输失败、流中断、显式 `--obfuscate-key` 写回失败 |
| 2 | 配置/用法错误：缺 `api_key`/`base_url`/`model`、配置缺失/非法、上下文文件缺失、多输入来源、选项冲突/多系统提示词来源、`--init` 目标上下文已存在、`--metadata-output` 配非 `json` 输出、结构化输出+流式、非法混淆 key 或解密失败 |
| 3 | 达到 `max_turns` 且未得到最终文本（默认 1024；`0` = 无限） |
| 4 | provider 返回非 2xx HTTP（stderr 包含状态码和响应体前 500 字符） |

代表性错误消息见 [cli.md](cli.md#关键错误消息)。

## 11. 多 agent 与递归

- **并行**：每个 agent 使用自己的上下文文件和工作目录（读取自己的 `gish.toml` 或使用 `-f`）。不要共享一个上下文文件：没有文件锁，并发追加不可靠。
- **递归**：模型可以通过 shell 直接运行 gish 来分派子 agent；子进程从自己的工作目录向上查找 `gish.toml`（或在命令中使用 `-f`）。多级递归可行，但没有递归深度或 token 预算限制；每一级都会增加请求和成本——请在提示词中限定子任务范围。
- **组合**：由于状态是纯文本 JSONL、输出是纯文本，可以用 git 做多分支对话、用 shell 脚本串联 agent，或用管道把 stdout 喂给其他工具。

## 12. 已知限制（速查）

- 没有并行工具调用（只执行第一个 `tool_calls` 条目）；没有自动上下文压缩；没有会话数据库/TUI；没有沙箱/审批；没有成本/预算控制。
- 流式仅限纯文本；JSON/JSONL 输出是缓冲的；被中断的流可能留下部分 stdout，且绝不追加部分消息。
- Ctrl+C 没有清理处理：在 Unix 上运行中的 shell 命令会在后台继续；在推理输出期间中断时，暗色推理样式可能仍然生效（执行 `reset` 恢复）。
- 只支持 OpenAI Chat Completions 兼容 provider（不支持 Anthropic/Gemini 原生或 Responses API）；透传/headers 之外的厂商差异需手动验证。
- 完整列表与注意事项见 [limitations.md](limitations.md)。
