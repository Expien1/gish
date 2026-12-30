# gish 实现需求文档

**语言**：Rust（edition 2024+）
**首要 Provider**：DeepSeek（OpenAI Chat Completions 兼容格式）
**唯一持久状态**：上下文 JSONL 文件（默认 `gish.jsonl`，可用 `--context-jsonl` 指定）

设计参考与取舍见 [design-notes.md](design-notes.md)。

## 1. 项目概述

gish 是一个单命令终端 agent harness。持久状态是一个纯文本 JSONL 文件；用户（或外部工具）向文件追加一条 `role: "user"` 消息，执行 `gish`，模型通过**唯一的 shell 工具**观察或改变环境，gish 把 assistant 消息和 tool 结果**追加回同一个 JSONL**。最终文本打印到 stdout。用户保留对 JSONL 的完全编辑权。

**成功标准**：`cargo tree` 传递依赖个位数；单二进制零运行时依赖；从敲命令到模型首响的认知摩擦力低；stdout 可被管道消费；在 Linux/macOS/Windows（PowerShell 5.1 与 7+）上 shell 闭环可运行。

**非目标（明确暂时不做）**：多 provider 抽象层；流式输出；并行工具调用；内置扩展机制；沙箱/审批流；session 恢复；TUI；`max-turns` 或 `shell-timeout` 的 CLI/配置文件暴露；AGENTS.md/SYSTEM.md 的自动加载。

## 2. 架构与数据流

```text
gish.jsonl（唯一持久状态）
    │
    ▼
[输入处理] ── 三种途径之一追加 user 消息（或检测末尾未处理的 user）
    │
    ▼
[加载] 按行序解析为 messages 数组
    │     第 1 行 = system；后续行 = user/assistant/tool
    │     assistant 的 tool_calls 与 reasoning_content 必须完整保留
    │
    ▼
[system 完整性检查] 哈希比对上次运行结束时的 system 内容
    │
    ▼
[Agent 循环]（轮数上限由 [runtime] max_turns 配置；默认 0 = 无限）
    │  POST {base_url}/chat/completions
    │  tools = [shell]，tool_choice = "auto"
    │  若 tool_calls 非空 → 取第一个 → 执行 shell → 追加 assistant + tool 行 → 继续
    │  若纯文本 → 追加 assistant 行 → 退出 0
    │
    ▼
[stdout] 最终文本（仅此内容）
[stderr] 所有诊断、警告、进度
```

**模块划分（强制）**：

```text
src/
  main.rs            # CLI 解析、调度
  config.rs          # 配置文件加载、逐级覆盖
  context.rs         # JSONL 解析/追加、system 哈希检查
  shell.rs           # shell 解析（配置/探测）、命令执行、超时、截断（不依赖 HTTP/JSON/CLI）
  secret.rs          # api_key 本机混淆/解密（无 I/O，仅 machine_id 读取）
  provider/
    mod.rs           # Provider trait（一个方法）
    openai_compat.rs # DeepSeek / OpenAI 兼容请求构造与响应解析
  loop.rs            # agent 循环，唯一协调 shell 与 provider 的地方
  types.rs           # Message、ToolCall、ShellOutput、Usage
```

`shell.rs` 必须是最早可独立测试的模块，不依赖 `ureq` 或 `serde_json`。

## 3. 依赖约束

### 3.1 允许的运行时依赖

| crate | 版本 | feature 配置 | 用途 |
|---|---|---|---|
| `ureq` | 3.x | `default-features = false`, `features = ["rustls", "json"]` | HTTP。**不要用 `rustls-no-provider`**，它不包含 root certs，未配置时会 panic |
| `serde` | 1.x | `features = ["derive"]` | 序列化 |
| `serde_json` | 1.x | `default-features = false`, `features = ["alloc"]` | JSON |
| `argh` | 0.1.x | 默认 | CLI 解析。实测比 clap 节省约 300KB 二进制体积 |
| `anyhow` | 1.x | 默认 | 错误处理 |
| `machine-uid` | 0.6.x | 默认 | 读取本机 machine_id（api_key 混淆绑定机器） |
| `sha2` | 0.11.x | `default-features = false`, `features = ["alloc"]` | SHA-256（key 流生成） |
| `base64` | 0.23.x | `default-features = false`, `features = ["alloc"]` | Base64URL 编码/解码（api_key 混淆存储） |

**禁止引入**：`tokio`、`reqwest`、`hyper`、`clap`、`duct`、任何 agent 框架、任何 shell 检测 crate、向量数据库、session 存储库。

### 3.2 `Cargo.toml` 强制配置

```toml
[profile.release]
lto = true
strip = true
codegen-units = 1
```

实现完成后必须记录 `ls -lh target/release/gish` 的数字和 `cargo tree` 去重后的依赖数，写入 README。

## 4. 上下文 JSONL 规范

默认文件名为 `gish.jsonl`（cwd 下）；`-c/--context-jsonl <path>` 可指定其他路径。下文以默认名 `gish.jsonl` 指代该文件。

### 4.1 文件结构

第 1 行**必须**是 `role: "system"` 的 JSON 对象。第 2..N 行是 `user`、`assistant`、`tool` 消息，按时间顺序追加。**gish 按行序原样组装为 `messages` 数组发送。**

其他位置出现的 `role: "system"` 行在加载时**忽略**，stderr 输出警告（`gish: system message at line N ignored; system must be first line`）。

### 4.2 每条消息的必需字段

**user**：`{"role":"user","content":"..."}`

**assistant（纯文本）**：`{"role":"assistant","content":"...","reasoning_content":"..."}`。`reasoning_content` 若模型返回则**必须保存**（见 §4.3）。

**assistant（带工具调用）**：

```json
{
  "role": "assistant",
  "content": null,
  "reasoning_content": "...",
  "tool_calls": [
    {"id": "call_xxx", "type": "function", "function": {"name": "shell", "arguments": "{\"command\": \"ls\"}"}}
  ]
}
```

**tool**：`{"role":"tool","tool_call_id":"call_xxx","content":"exit_code: 0\nstdout:\n..."}`

### 4.3 `reasoning_content` 硬性回传要求

**事实（非设计选择）**：DeepSeek 思考模式下，携带 `tools` 参数的请求，历史中每一条 assistant 消息的 `reasoning_content` **必须完整回传**给 API，**即使该轮模型未实际进行工具调用**。不回传会导致 HTTP 400。`reasoning_content` 与 `content` 同级返回。

**实现要求**：

- `types.rs` 的消息结构体必须包含 `reasoning_content: Option<String>`，带 `skip_serializing_if = "Option::is_none"`。
- JSONL 反序列化后，assistant 消息的 `reasoning_content` **原样放入下一次请求的 `messages`**。
- 如果模型返回了 `reasoning_content` 但 gish 没有保存，**这是实现 bug，不是可选优化**。

### 4.4 工具定义不进入 JSONL

shell 工具的 schema 由代码生成（`provider/openai_compat.rs`），用户不可通过编辑 JSONL 修改工具定义。模型通过 shell 无法改变自身的能力边界。工具 description 使用英文，并动态附加一行稳定的执行环境信息：`Current shell: <绝对路径> (<shell 类型>).`（不含语法提示列表、cwd 或易变版本号），使模型直接知道该用哪种 shell 语法，且同一配置下保持请求前缀稳定。

### 4.5 初始化模板

`gish --init` 默认生成当前目录的 `gish.jsonl`（若指定 `--context-jsonl <path>` 则生成该路径；文件已存在则报错退出，不覆盖），同时生成 `gish.toml` 配置模板（目标为 `--config` 指定路径或默认 `gish.toml`；已存在则保留原文件并在 stderr 提示）。模板使用 `[provider]` / `[runtime]` / `[output]` / `[repair]` 四个表：`[runtime]`、`[output]`、`[repair]` 显式填入 gish 全部默认值（绝对 shell 路径、`max_turns=0`、`obfuscate_api_key=true`、`enable_tools=true`、`format="text"`、`metadata=false`、`tools="off"`、`thinking=false`、`color="auto"`、`invalid_lines=true`、`tool_pairing=true`），`[provider]` 字段默认全部注释掉（含 `# api_key`，表示 provider 侧设置而非 gish 运行默认值，需用户手动填写）。不提供 `--api-key` 参数以避免密钥留在 shell 历史/进程列表。`gish --init <file>` 可额外传入一个位置参数：读取该文件全文（去掉可能的 UTF-8 BOM）作为 system prompt；不提供时使用下面的默认**极简 system prompt**；文件不可读时报错退出 2 且不创建任何文件。默认模板例如：

```json
{"role":"system","content":"You are gish, a terminal assistant. Complete the user's request accurately and efficiently however you judge best, and be concise."}
```

**这个 system prompt 是模板内容，用户可自由编辑**。gish 不区分“内置”和“用户”system——JSONL 第一行是什么，就是什么。默认提示词不含工具描述（工具能力由请求中的 `tools` schema 表达），因此 `--no-tools` 下不会出现提示词矛盾。

## 5. CLI 接口

```text
gish [OPTIONS] [MESSAGE...]
gish --init [--context-jsonl <path>] [SYSTEM_PROMPT_FILE]
gish --version
```

| 参数 | 简写 | 必填 | 说明 |
|---|---|---|---|
| `--context-jsonl <path>` | `-c` | 否 | JSONL 上下文文件路径；默认 `gish.jsonl` |
| `--config <path>` | `-f` | 否 | 指定 TOML 配置文件；给出后不再自动查找 `gish.toml` / 用户配置，仅使用内置默认值 + 该文件；文件缺失或非法退出 2 |
| `--input <value>` | 无 | 否 | 一条 user 输入：值为已存在文件路径时读取文件全文，否则按字面文本 |
| `--init` | `-i` | 否 | 生成上下文模板（未指定 `-c` 时 `gish.jsonl`；已存在退出 2）与 `gish.toml` 配置模板（`--config` 路径或默认 `gish.toml`；已存在保留原文件并提示）；stderr 输出下一步提示（填写 `[provider] api_key`、运行 `gish "your task"`、查看 `--help`），stdout 为空，退出 0；可附带位置参数 `SYSTEM_PROMPT_FILE` 读取文件全文作为新上下文的 system 消息（不提供时用内置模板，文件不可读退出 2 且不创建文件） |
| `--version` | `-v` | 否 | 打印版本号，退出 0 |
| `--json` | `-j` | 否 | 输出格式设为 JSON（等价 `[output] format = "json"`）；正常结束时 stdout 输出 `{"messages":[...], "usage":{...}?}`；错误只写 stderr；与 `--init`/`--version` 互斥（退出 2） |
| `--show-metadata` | 无 | 否 | 仅 JSON 有效：输出汇总 `usage`（prompt/completion/cache）；纯文本下报错退出 2 |
| `--show-tools <mode>` | 无 | 否 | `off`（默认）/`call_only`（仅工具调用命令）/`all`（命令 + 模型可见结果）；显式给出时覆盖 `[output] tools` |
| `--show-thinking` | 无 | 否 | 输出中包含模型 `reasoning_content`（默认不输出） |
| `--no-tools` | `-nt` | 否 | 关闭 shell 工具调用，退化为纯文本聊天：请求不带 `tools`/`tool_choice`，循环一轮结束；覆盖 `[runtime] enable_tools`；与 `--show-tools`（仅控制显示）无关 |
| `--color <mode>` | 无 | 否 | 文本输出颜色：`auto`（默认，按流判断 TTY/NO_COLOR/TERM=dumb）、`always`、`never`；JSON stdout 永不着色 |
| `--help` | `-h` | 否 | 打印用法说明后退出 0 |
| `MESSAGE...` | — | 否 | 位置输入，语义与 `--input` 完全相同（多个参数先以空格连接，若结果是已存在文件路径则读取文件） |

`--input "hi"` 与位置参数 `"hi"` 等价；`--input prompt.txt` 与位置参数 `prompt.txt` 等价（文件存在时读取内容）。选项可写在消息前或后；消息以 `-` 开头时用 `--` 结束选项解析。`--model` 已移除，模型只由配置文件决定；需要不同模型时使用不同配置文件配合 `--config`。

**退出码**：

| 码 | 含义 |
|---|---|
| 0 | 成功（模型返回最终文本，或 `--init` 成功，`--version`，或无待处理输入） |
| 1 | 运行时错误（I/O、JSON 解析失败、provider 解析/传输失败） |
| 2 | 配置/使用错误（配置缺少 `api_key`、配置文件缺失或非法、上下文文件不存在且未 `--init`、多输入来源、参数错误、`--init` 目标已存在、`--show-metadata` 配纯文本、`--json` 与 `--init`/`--version` 冲突） |
| 3 | 配置了正整数 `max_turns` 并达到上限仍未获得纯文本回答（默认无限不触发） |
| 4 | Provider API 返回 HTTP 非 2xx |

**stdout 只输出用户选择的内容**：默认仅模型最终回答；`--show-thinking` 增加 reasoning；`--show-tools` 控制工具命令/模型可见结果（纯文本实时输出、无 `gish>`/`gish<` 等自造装饰，`all` 时结果内容为模型可见版本）；`--json` 时正常结束输出单个 JSON 对象（贴近 OpenAI 原生消息：`messages` 为本次运行模型生成的消息，按 tools/thinking 过滤；`--show-metadata` 时加汇总 `usage`；错误不写 stdout），详见 [json.md](json.md)。**错误、警告、修复通知等所有诊断只写 stderr**；删除 `-v`。

## 6. 配置

### 6.1 配置文件来源与层级

- 给出 `--config <path>`（`-f`）时：使用**内置默认值 + 该文件**，不再读取默认 `gish.toml` 或用户级配置；文件必须存在且合法。
- 未给出 `--config` 时，从低到高叠加：
  1. 内置默认值
  2. 用户级 `~/.config/gish/config.toml`（或 `$XDG_CONFIG_HOME/gish/config.toml`）
  3. 项目级 `gish.toml`（从 cwd 向上查找，直到 git root 或文件系统根；旧文件名 `.gish.toml` 不再识别）

**逐级覆盖**：高优先级中出现的字段覆盖低优先级，未出现的字段继承低优先级。缺失的默认配置文件静默忽略；非法值/未知字段报错退出 2。

### 6.2 配置文件内容（只允许以下字段）

配置按归属分为四个表（顶层键必须位于表内）：

```toml
[provider]                  # 模型/端点/密钥
api_key = "sk-..."
base_url = "https://api.deepseek.com"
model = "deepseek-flash"
reasoning_effort = "high"   # 可选；不填则不传，用厂商默认
max_tokens = 4096           # 可选；正整数，不填不传

[runtime]                   # 执行环境
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"
max_turns = 0               # 可选；单次运行最大模型请求轮数；0 = 无限（默认），正整数 = 硬上限
obfuscate_api_key = true    # 可选；true（默认）时把明文 api_key 混淆后写回配置文件
enable_tools = true         # 可选；false 时不发 tools、不执行工具（纯文本聊天）

[output]                    # 输出策略
format = "text"             # text | json
metadata = false            # 仅 json：输出汇总 usage
tools = "off"               # off | call_only | all
thinking = false            # 输出 reasoning_content
color = "auto"              # auto | always | never

[repair]                    # 上下文自动修复开关（默认均 true）
invalid_lines = true        # 删除首行后的非法 JSON 行并写回
tool_pairing = true         # 删除不配对的 tool / tool_calls 并写回
```

关闭某项修复时，加载阶段遇到对应问题直接以退出码 1 报错（带行号与原因），不修改文件、不发起请求。

`[runtime] shell` 可填绝对/相对路径或 PATH 中的名称；支持 bash/zsh/sh/dash/ksh/fish/ash/pwsh/powershell/cmd，未知或不存在则退出 2。首次解析后把绝对路径写回当前生效配置文件（`--config` 文件 > 项目 `gish.toml` > 已存在用户配置），保留其余内容与注释；之后不再探测。

**`reasoning_effort` 的映射**（DeepSeek 事实）：请求传入的 effort 与实际推理 effort 的映射为 `minimal→low`、`low→low`、`medium→high`、`high→high`、`xhigh→high`、`max→max`、`ultra→max`。DeepSeek 思考模式默认开启，默认 effort 为 `high`。gish 不填该字段时不传 `reasoning_effort`，让厂商默认生效。

**不进入配置文件的字段**：`DEFAULT_TIMEOUT_S`、`MAX_TIMEOUT_S`、`OUTPUT_MAX_CHARS`、工具 schema（均为代码常量）。轮数上限已作为 `[runtime] max_turns` 开放，默认 `0` 表示无限。`temperature`/`top_p`/`presence_penalty`/`frequency_penalty` 在 DeepSeek 思考模式下不生效、`thinking` 不属于当前 API 格式，均不加入配置。

### 6.3 模型名称

DeepSeek 当前正式模型名：`deepseek-flash`（对应 DeepSeek-V4.1-Flash）和 `deepseek-v4-pro`（对应 DeepSeek-V4-Pro）。旧名称 `deepseek-v4-flash` 和 `deepseek-v4-flash-vision-exp` 仍被接受，但对应模型已退役，请求由 DeepSeek-V4.1-Flash 服务。**默认模型名使用 `deepseek-flash`**，不硬编码 `deepseek-v4-flash`。想使用不同模型请准备不同配置文件并用 `--config` 选择。

### 6.4 API Key

API key 保存在配置文件的 `api_key` 字段中，**不再从环境变量读取**（`DEEPSEEK_API_KEY` 被忽略）；不提供 `--api-key` 参数，也不允许写入 JSONL。配置缺少 `api_key` 时在写文件、发起任何网络请求前以退出码 2 退出，stderr 输出 `gish: api_key not set in config`。API key 不得出现在 stdout、JSONL 或日志中。配置文件含密钥，建议加入 `.gitignore`。

**api_key 混淆**（默认开启，`[runtime] obfuscate_api_key = true`）：`api_key` 为明文且开关开启时，在发起请求前混淆并写回**提供该 key 的配置文件**（只替换 `api_key` 行，保留其他内容与注释）。存储格式 `gish-enc:<salt>:<base64url(ciphertext)>`：`salt` 为 Unix 纳秒时间戳，`seed = SHA256(machine_id || salt)`，`keystream_block[i] = SHA256(seed || i_be_u64)`，明文与截断到等长的密钥流逐字节 XOR 后做 Base64URL（无填充）；`machine_id` 由 `machine-uid` 读取。带前缀的值总是解密后使用（开关关闭时也解密且不写回明文）；前缀存在但格式非法退出 2，解密结果非 UTF-8 退出 2 并提示重填明文。该机制是混淆/机器绑定而非加密，同机可还原；详见 [config.md](config.md#api_key-混淆)。

## 7. 输入处理

### 7.1 输入来源

1. **`--input <value>`**：值为已存在文件路径时读取文件全部内容，否则作为字面文本；**追加**一条 `role: "user"` 行到 JSONL。
2. **位置字符串参数 `MESSAGE...`**：先以空格连接，再按与 `--input` 相同规则解析（已存在文件路径读取全文，否则字面文本）；追加一条 `role: "user"` 行。
3. **stdin 不是终端**（管道或重定向，用 `std::io::IsTerminal` 判断）：读取全部 stdin（空 stdin 不算输入），追加一条 `role: "user"` 行。
4. **JSONL 末尾未处理的 `role: "user"` 行**：仅当前三种来源都未提供时作为后备。

**如果多个显式来源同时提供**（例如 `--input "a"` 加位置参数 `"b"`，或输入加管道 stdin）：报错退出（退出码 2），stderr 说明只提供一种输入来源。不合并、不猜测。

### 7.2 途径 1–3 的追加语义

外部文本**不需要**是 JSONL。gish 负责包装为 `{"role":"user","content":"<文本>"}` 并追加到文件末尾，然后运行。**追加，不是替换**。

### 7.3 途径 4 的“未处理”判定

**判定规则**：JSONL 最后一行是 `role: "user"`。一旦 gish 运行，它会追加 assistant 消息，最后一行不再是 user。**不需要追踪“已处理行号”或写入额外元数据。**

如果连续追加了多条 user 行，**全部发送**（JSONL 行序即消息序）。不合并、不去重。

### 7.4 无任何输入时

退出码 0，stderr 输出：

```text
gish: no pending user input. Append a user message to the context file, or provide input via --input, positional argument, or stdin.
```

**不静默退出**。

## 8. Shell 工具契约

### 8.1 工具 schema（硬编码）

```json
{
  "type": "function",
  "function": {
    "name": "shell",
    "description": "Execute one shell command locally. Returns exit_code, stdout, stderr (merged). Working directory inherits gish's cwd. stdin is closed.\nCurrent shell: <absolute path> (<shell type>).",
    "parameters": {
      "type": "object",
      "properties": {
        "command": {"type": "string", "description": "Shell command to execute"},
        "timeout_s": {
          "type": "number",
          "description": "Optional timeout in seconds (not milliseconds). Defaults to 600; max 3600."
        }
      },
      "required": ["command"]
    }
  }
}
```

### 8.2 超时语义

| 项 | 值 | 位置 |
|---|---|---|
| 默认值 | **600 秒** | 代码常量 `DEFAULT_TIMEOUT_S` |
| 上限 | **3600 秒** | 代码常量 `MAX_TIMEOUT_S` |
| 模型传入 `timeout_s` | 允许 | 工具参数 |
| 越界值（<1 或 >3600） | **拒绝执行**，不静默钳制 | tool result 返回错误文本：`gish: timeout_s must be between 1 and 3600 seconds, got {value}; command not run` |

**超时后杀死命令及其启动的所有子进程**，不只是主进程。实现方式：Unix 用进程组（`setsid` + `kill(-pgid)`），Windows 用 Job Object 或 `taskkill /T /F /PID`。具体实现由 `shell.rs` 负责，但契约是“没有孤儿进程残留”。

### 8.3 输出契约

- **stdout 和 stderr 合并返回**（不是分开字段）。模型看到的 tool result 是单一文本。
- 输出末尾附加状态行：`[exit N, T.Ts]`，超时则为 `[killed after Ns timeout]`。
- **输出超过 `OUTPUT_MAX_CHARS = 100_000` 时，在中间截断**：保留前 50KB + `\n[gish: output truncated, middle omitted]\n` + 后 50KB。完整输出保存到临时文件，路径附在 tool result 末尾。中间截断比只保留开头更不容易丢失末尾的错误信息。
- **非零退出码不是工具执行失败**。模型能看到 `exit_code: N` 并自行判断。只有 spawn 失败（可执行文件不存在、权限拒绝）才返回 `Err`。

### 8.4 Shell 解析

- `[runtime] shell` 指定路径或名称时按其解析为绝对可执行路径，按可执行文件名判断类型：
  - bash/zsh/sh/dash/ksh/fish/ash：`<shell> -c <command>`
  - pwsh：`<shell> -NoLogo -NoProfile -NonInteractive -Command <command>`
  - powershell（5.1）：同参数 + UTF-8 输出与退出码兼容层
  - cmd：`<shell> /D /C <command>`
  - 未知 shell 或文件不存在：配置错误，退出码 2
- 未配置时自动探测：Unix `$SHELL` 优先、PATH 中 `bash` 兜底；Windows PATH 中 `pwsh` → `powershell` → 系统目录 PowerShell。
- 解析结果（绝对路径 + 类型）写回当前生效配置文件（见 §6.2），后续运行直接读取；工具 description 同步包含该路径与类型，模型无需试错。
- PowerShell 5.1 兼容层：命令经环境变量 `GISH_SHELL_COMMAND` 传入，外层先设 UTF-8 输出编码再 `Invoke-Expression`，并从 `$Error`/`$LASTEXITCODE` 还原非零退出码。

### 8.5 stdin 与工作目录

- **stdin 不开放**：shell 命令从 `/dev/null`（Unix）或 `NUL`（Windows）读取，防止模型意外阻塞。
- **工作目录继承 gish 进程的 cwd**。每条 shell 命令在独立进程中执行，`cd` 不持久化。
- **环境变量继承** gish 进程环境，不清理。

## 9. Provider：OpenAI 兼容格式

### 9.1 请求构造

`POST {base_url}/chat/completions`

```json
{
  "model": "<model>",
  "messages": [...],
  "tools": [<shell schema>],
  "tool_choice": "auto",
  "stream": false
}
```

当 `[runtime] enable_tools = false` 或 CLI `-nt/--no-tools` 时，请求体省略 `tools` 与 `tool_choice`，仅发送聊天补全。

`reasoning_effort`：如果配置文件有值，加入请求体顶层；否则**不传**。

**不要传** `temperature`、`presence_penalty`、`frequency_penalty`：思考模式下这些参数不生效，设置不报错但被忽略。

**不要传** `thinking` 字段：gish 使用 OpenAI Chat Completions 格式，思考模式由 `reasoning_effort` 控制；`thinking` 是 Anthropic/Responses API 格式的字段，不在 gish 的 v1 范围内。

### 9.2 响应解析

`choices[0].message` 两种形态：

**纯文本**：`content` 非空，`tool_calls` 不存在或为空 → 循环结束。

**工具调用**：`tool_calls` 数组非空 → **只取 `tool_calls[0]`**，忽略其余，stderr 警告（`gish: multiple tool_calls returned; only the first is executed`）。解析 `function.arguments` 为 JSON，取 `command` 和可选 `timeout_s`。

`function.arguments` 是 **JSON 字符串**，需要 `serde_json::from_str`。解析失败或缺少 `command`：把错误作为 tool result 回注（`exit_code: -1\nstderr: gish: invalid tool arguments`），继续循环，不中断。

**`usage` 解析**：DeepSeek 的缓存字段是**顶层** `usage.prompt_cache_hit_tokens` 和 `usage.prompt_cache_miss_tokens`，不是 OpenAI 的嵌套 `prompt_tokens_details.cached_tokens`。`types.rs` 的 `Usage` 结构体应同时支持两种形状（用 `Option` 字段），以便未来兼容 OpenAI。stderr 在 `--verbose` 或错误时输出命中/未命中 token 数。

## 10. Agent 循环

```text
max_turns = cfg.runtime.max_turns   # None (0) = 无限；Some(n) = 上限

messages = load_jsonl(context_file)
system_hash = hash(messages[0])
turn = 0

loop:
    if max_turns is Some(limit) and turn >= limit:
        eprintln("gish: MAX_TURNS reached without final answer")
        exit(3)
    turn += 1
    resp = provider.chat(messages, tools=[shell], reasoning_effort=cfg.reasoning_effort, max_tokens=cfg.max_tokens)
    append_usage_to_stderr(resp.usage)          # 可选诊断

    if enable_tools is false:                    # 纯文本聊天：一轮结束
        if resp.tool_calls is non-empty: warn and ignore
        append_assistant_message(resp)           # 含 content 和 reasoning_content
        print_stdout(resp.content)
        break
    if resp.tool_calls is empty:
        append_assistant_message(resp)           # 含 content 和 reasoning_content
        append_to_jsonl(context_file, assistant_msg)
        print_stdout(resp.content)
        break

    tc = resp.tool_calls[0]
    append_to_jsonl(context_file, assistant_msg_with_tool_calls_and_reasoning)
    shell_out = shell.run(tc.command, tc.timeout_s)   # 超时/截断/合并输出
    append_to_jsonl(context_file, tool_message(tc.id, shell_out))
    messages = load_jsonl(context_file)           # 重新加载，保证与磁盘一致

# 运行结束后
if hash(load_jsonl(context_file)[0]) != system_hash:
    eprintln("gish: system message was modified during this run; review the context file")
    # 下一次运行加载修改后的 system（用户可见警告，但不阻止）
```

**关键实现细节**：

- 每轮从**磁盘重新加载 JSONL** 作为 `messages`，而不是在内存中维护一份与文件可能分叉的副本。这保证 `reasoning_content` 和 `tool_calls` 的序列化/反序列化路径在每轮都被真实测试。
- 追加操作必须**原子**：写临时文件 + rename，或使用 `OpenOptions::append(true)` 逐行写入并 `sync`。个人对话量下两种都可接受；**优先 append + sync**，避免 rename 在 Windows 上的文件锁问题。
- 配置正整数 `max_turns` 并达到上限时，**不写回模型文本**；最后一条 tool result 已完整保存在 JSONL 中，摘要打印到 stderr，退出码 3。默认无限轮不会触发。

**追加格式**（gish 自己写入的 assistant 和 tool 行）：

- assistant 纯文本：`{"role":"assistant","content":"<text>","reasoning_content":"<if any>"}`
- assistant tool call：`{"role":"assistant","content":null,"reasoning_content":"<if any>","tool_calls":[...]}`
- tool：`{"role":"tool","tool_call_id":"<id>","content":"<merged output>"}`

## 11. System 完整性检查

### 11.1 机制

运行开始时记录 `messages[0]`（system 消息）的哈希（如 SHA-256 的前 16 字节，或直接比较规范化后的字符串）。运行结束后**重新加载** JSONL 第一行，比较哈希。

- **匹配**：正常退出。
- **不匹配**：stderr 输出 `gish: system message was modified during this run; review the context file`。**不还原，不阻止**。下一次运行加载的是修改后的 system（用户已经收到警告，有机会审查或还原）。

### 11.2 为什么需要这个检查

Persona Persistence Attacks 论文把“模型修改自己的持久化身份文件”定义为一类独立的攻击面：持久化身份文件（CLAUDE.md、AGENTS.md、SOUL.md 等）被自动加载为 system 级上下文，模型修改后跨 session 持久化，形成自复制的行为后门。gish 的单文件架构是这个攻击面的最小化版本。哈希检查不是沙箱，它只提供**可见性**：用户可以在下一次运行前看到警告并决定是否还原。

## 12. 错误处理

| 场景 | 行为 | 退出码 |
|---|---|---|
| 自动修复关闭且上下文含非法行/坏配对 | 列出问题行并以退出 1 失败，不修改文件、不请求 API | 1 |
| 工具禁用时服务端仍返回 `tool_calls` | stderr 警告并忽略，按普通回复结束（不执行） | 0 |
| 工具禁用但上下文含旧 `tool`/`tool_calls` 消息 | 启动时 stderr 警告（不改文件；部分服务端可能拒绝） | 继续 |
| `api_key` 混淆串格式非法或无法在本机解密 | stderr 说明，不发起请求、不改写文件 | 2 |
| 写回混淆 `api_key` 或 shell 失败 | stderr 警告，本次继续 | 继续 |
| 配置缺少 `api_key` | stderr `gish: api_key not set in config`，不写文件、不发起网络请求 | 2 |
| `--json` 与 `--init`/`--version` 同用 | stderr 说明用法错误（stdout 不输出） | 2 |
| `--show-metadata` 与纯文本输出同时生效 | stderr `gish: --show-metadata requires JSON output (--json or [output] format = "json")` | 2 |
| 上下文文件不存在且未 `--init` | stderr 提示，建议 `--init` | 2 |
| `--config` 指定文件缺失或配置非法 | stderr 说明原因 | 2 |
| HTTP 非 2xx | stderr status code + 响应体前 500 字符 | 4 |
| 响应 JSON 不符合预期 | stderr 解析错误 + 原始响应前 500 字符 | 1 |
| `tool_calls[0].function.arguments` 非法 JSON 或缺少 `command` | 回注 tool result `exit_code: -1\nstderr: gish: invalid tool arguments`，继续循环 | 不中断 |
| shell spawn 失败 | tool result 包含错误文本，模型可见 | 不中断 |
| 达到配置的正整数 `max_turns` 上限 | stderr 提示，摘要 | 3 |
| 首行之后的 JSONL 行非法 JSON/无法解析为 message | 删除该行并原子写回文件，stderr 指出行号并警告（不整体失败） | 继续 |
| 首行缺失/非法/不是 system | 报错，不修改文件 | 1 |
| JSONL 非第一行出现 system | 忽略该行，stderr 警告 | 继续 |
| assistant `tool_calls` 或对应 `tool` 消息缺失配对 | 删除缺失的另一半（仅确定不可用的内容）并原子写回文件，stderr 逐条警告；未知 role 等不确定项不删、交 API 报错 | 继续 |

## 13. 测试要求

### 13.1 单元测试（`cargo test`，不依赖网络）

**`shell.rs` 必须覆盖**：

| 用例 | 断言 |
|---|---|
| 长输出（>100KB） | stdout 截断到 100KB 以内，中间截断标记存在，完整输出文件存在 |
| 超时（`sleep 60`，`timeout_s=1`） | 返回 `TimedOut`，`exit_code: None`，进程被杀死且无子进程残留 |
| 非零退出（`exit 1`） | `exit_code: 1`，**不是** `Err` |
| 无输出（`true`） | `exit_code: 0`，输出为空 |
| stderr 大量输出 | 合并输出中包含 stderr 内容，截断正确 |
| 命令不存在 | `exit_code: 127`（或平台等价），输出包含 shell 错误 |
| `timeout_s` 越界（0 或 9999） | **拒绝执行**，返回错误文本，命令未运行 |

**`context.rs`**：JSONL 解析（含 `reasoning_content`、`tool_calls`、`tool_call_id` 的往返）；system 第一行约束；非第一行 system 忽略并警告；追加后行数正确；system 哈希检测。

**`provider/openai_compat.rs`**：用固定 JSON fixture 测试纯文本响应、tool_calls 响应、并行 tool_calls 只取第一个、非法 arguments 降级、`usage` 顶层缓存字段解析。**不发网络请求。**

**`config.rs`**：逐级覆盖顺序；缺失文件静默使用低优先级；非法值报错或警告。

### 13.2 集成测试（门控，`GISH_INTEGRATION=1`）

最小闭环：`--init` 生成默认 `gish.jsonl` 模板 → 追加一条 user 消息（“列出当前目录的 .rs 文件”）→ 运行 `gish` → 断言退出码 0，stdout 非空，JSONL 末尾有 assistant 消息，且 assistant 消息包含 `reasoning_content`（如果模型返回了它）。

测试 harness 通过把 `DEEPSEEK_API_KEY` 写入临时 `gish.toml` 注入 key（gish 本身不读取该环境变量）。**这些测试默认跳过**，避免 CI 消耗 API 配额。

## 14. 分阶段实现计划

### 阶段 0：骨架 + shell 契约（优先）

**交付**：`cargo build` 成功；`shell.rs` 全部单元测试通过；`--init` 和 `--version` 可用。

**不要先写 HTTP 代码**。先让 shell 契约可信。

### 阶段 1：DeepSeek 纯文本闭环

**交付**：`openai_compat.rs` 发不带 `tools` 的最小请求，解析文本响应；`main.rs` 加载 JSONL、构造 messages、打印响应。

**验收**：在配置 `api_key` 后，运行 `gish -c ctx.jsonl`（其中末尾有 user 行）打印模型回复，退出码 0。**验证 `reasoning_content` 被保存到 JSONL**。

### 阶段 2：Shell 工具闭环

**交付**：`loop.rs` 实现单轮 tool call 循环；`openai_compat.rs` 加入 `tools` 和 `tool_calls` 解析；`shell.rs` 被循环调用；`MAX_TURNS` 上限生效；每轮从磁盘重新加载 JSONL。

**验收**：模型发起 `shell` 工具调用，gish 执行命令，tool result 回注，模型给出最终文本；**第二轮请求成功（证明 `reasoning_content` 和 `tool_calls` 回传正确）**；JSONL 包含完整的 assistant + tool 行。

### 阶段 3：输入处理 + 配置 + 完整性检查

**交付**：输入来源（`--input`/位置参数统一语义、stdin 管道检测、待处理 user 后备）；无输入时的行为；配置文件逐级覆盖与 `--config`、`gish.toml`、配置文件内 `api_key`；`reasoning_effort` 透传；system 哈希检查；工具配对自动修复。

**验收**：分别用 `--input`（文本与文件路径）、管道、位置参数触发一次完整运行；确认只接受一种输入；修改 JSONL 第一行 system 后运行，stderr 出现警告；破坏 tool 配对后运行自动修复。

### 阶段 4：跨平台构建与文档

**交付**：Linux/macOS/Windows 构建通过；release 二进制体积和依赖数记录；README 包含安装、依赖数、典型任务总交互步数、以及一个真实运行示例（含 JSONL 前后 diff 摘要）。

**验收**：`ls -lh target/release/gish` 数字在 README 中；`cargo tree` 去重后 ≤ 10；Windows PowerShell 5.1 和 7+ 各跑通一次 shell 闭环。

## 15. 完成定义（DoD）

- [ ] `cargo build --release` 在 Linux、macOS、Windows 成功。
- [ ] `cargo tree` 去重后运行时依赖 ≤ 10，且不包含禁止列表中的 crate。
- [ ] `shell.rs` 单元测试全部通过，覆盖 §13.1 的 7 个用例。
- [ ] 集成测试（门控）在 DeepSeek 上跑通至少一个完整 tool call 闭环，且第二轮请求成功（`reasoning_content` 回传正确）。
- [ ] JSONL 中每一条 assistant 消息的 `reasoning_content`（若模型返回）被保存，并在下一次请求中原样放回。
- [ ] `role: "system"` 只出现在 JSONL 第一行时生效；其他位置被忽略并警告。
- [ ] `timeout_s` 越界时命令**不执行**，模型收到明确错误文本。
- [ ] 超时杀死进程树，无孤儿进程。
- [ ] stdout 只输出最终文本；stderr 输出所有诊断；退出码与 §5 一致。
- [ ] `gish --init` 生成的模板第一行是合法的 system message，用户可直接编辑。
- [ ] 无输入时退出码 0 且 stderr 有提示，不静默退出。
- [ ] system 哈希检查生效：运行期间 system 被修改时 stderr 警告。
- [ ] README 记录二进制体积、依赖数、一个真实运行示例。

## 16. 实现者须知：事实、判断与已知风险

**事实（必须遵守，不是可选项）** ：

- DeepSeek 携带 `tools` 的请求中，历史 assistant 消息的 `reasoning_content` 必须完整回传，否则 HTTP 400。
- DeepSeek 思考模式默认开启、默认 effort 为 `high`；`temperature`/`presence_penalty`/`frequency_penalty` 在思考模式下不生效。
- DeepSeek 缓存字段是顶层 `usage.prompt_cache_hit_tokens` / `prompt_cache_miss_tokens`，不是 OpenAI 嵌套形状。
- 当前正式模型名是 `deepseek-flash` 和 `deepseek-v4-pro`；`deepseek-v4-flash` 是仍被接受但已退役的别名。
- `ureq` 3.x 的 `rustls` feature 默认使用 `ring` provider；**不要用 `rustls-no-provider`**，它需要手动配置 root certs，否则会 panic。
- `tool_calls[0].function.arguments` 是 JSON 字符串，需要解析；`tool_call_id` 必须与 assistant 的 `tool_calls[].id` 配对。

**判断（可以在不破坏 DoD 的前提下调整，但需记录理由）** ：

- `max_turns` 默认无限（参考 FreeHand/pi 的较长任务策略），可配置正整数上限；`DEFAULT_TIMEOUT_S = 600`、`MAX_TIMEOUT_S = 3600`、`OUTPUT_MAX_CHARS = 100_000` 的具体数值可按实测调整。设计参考见 [design-notes.md](design-notes.md)。
- 中间截断（前 50KB + 后 50KB）vs 只保留开头：建议中间截断，但可替换为“保留开头 + 末尾 10KB”等变体。
- 每轮从磁盘重新加载 JSONL vs 内存维护：推荐重新加载，但内存维护 + 结束时一次性写入也可接受（需保证崩溃不丢已确认的 tool result）。
- 配置文件从 cwd 向上查找 git root：这是建议的解析策略，具体停止条件可由实现者决定。

**已知风险（必须在 README 中明确记录）** ：

- **模型可通过 shell 修改 JSONL 中的 system 消息**。system 哈希检查只提供 stderr 可见性，不阻止，不还原。这是“用户风险自担”边界的一部分，但用户在下一次运行前会收到警告。
- **默认无限轮**：`[runtime] max_turns` 默认 `0`（无限），模型陷入循环时只能终止进程或由用户配置正整数上限；gish 没有内置自动上下文压缩，超长会话需用户自行精简上下文。
- **v1 不支持并行工具调用**。模型返回多个 `tool_calls` 时只执行第一个，其余被忽略（stderr 警告）。
- **v1 不做流式**。长响应期间用户看不到中间输出；`ureq` 的同步模型是原因之一，但不是不可克服的障碍。

## 17. 给实现 agent 的立即行动项

1. 创建 `Cargo.toml`，写入 §3.1 依赖和 §3.2 release profile。
2. **先写 `shell.rs` 和 §13.1 的单元测试**，用 `cargo test` 验证。不要先写 HTTP。
3. 用 `ureq` 对 DeepSeek 发一个不带 `tools` 的最小请求，确认 TLS 配置正确（用 `rustls` feature，不要 `rustls-no-provider`），确认配置文件 `api_key` 读取和 `Authorization: Bearer` 头格式。
4. 在最小请求跑通后，加入 `tools` 和 `tool_calls` 解析，进入阶段 2。**特别验证第二轮请求成功**——如果失败并返回 400，首先检查 `reasoning_content` 是否被保存并回传。
5. 每完成一个阶段，运行对应验收标准，记录实际输出（二进制体积、依赖数、退出码、JSONL 前后行数），不要只依赖单元测试通过。

**文档结束。** 实现中如果发现 §16 的“事实”与真实 API 行为不符，以真实响应为准，并在代码注释和 README 中记录偏差；如果发现“判断”部分的某个决策在实践中明显不合理，在不破坏 DoD 的前提下调整并记录理由。
