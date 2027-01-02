# gish 实现需求

**语言**：Rust（edition 2024+）  
**Provider**：OpenAI Chat Completions 兼容端点（以 DeepSeek 为测试参考）  
**唯一持久状态**：上下文 JSONL 文件（默认 `gish.jsonl`，用 `-c/--context` 设置）

本文定义需求与设计约束；各专题文档是精确契约的唯一事实来源——这里不重复细节：

| 主题 | 唯一事实来源 |
|---|---|
| CLI 选项、冲突、输入、颜色、退出码、错误 | [cli.md](cli.md) |
| 配置查找/分层/字段/透传/模板/api_key 混淆 | [config.md](config.md) |
| 上下文 JSONL 格式、修复规则、system 哈希机制 | [context.md](context.md) |
| Shell 工具契约、超时、截断、shell 解析 | [shell.md](shell.md) |
| JSON/JSONL 输出 schema 与过滤规则 | [json.md](json.md) |
| 模块职责、依赖方向、数据流 | [architecture.md](architecture.md) |
| 测试分层与检查命令 | [testing.md](testing.md) |
| 设计参考与取舍理由 | [design-notes.md](design-notes.md) |

## 1. 项目概述

gish 是单命令的终端 agent harness：持久状态是一个可编辑的纯文本 JSONL 文件；用户（或外部工具）提供输入，模型通过唯一的 `shell` 工具观察或改变环境，gish 把 assistant 消息和工具结果追加回同一个 JSONL，最终输出到 stdout。用户始终保留对 JSONL 的完全编辑权。

**成功标准**：单二进制，除允许清单外零运行时依赖；从输入命令到模型首次响应顺畅；stdout 管道友好；shell 循环在 Linux/macOS/Windows（PowerShell 5.1 与 7+）上工作；仅通过配置即可使用 OpenAI 兼容 provider（透传、headers、endpoint；不改代码）。

**非目标（明确不做）**：多 provider 协议翻译（Anthropic Messages/Gemini 原生/Responses）；并行工具调用；内置扩展机制；沙箱/审批流；会话数据库/恢复；TUI；自动上下文压缩；自动加载 AGENTS.md/SYSTEM.md；成本/预算控制；JSON 流式；信号/中断处理器。

## 2. 架构与数据流

高层流程：

```text
上下文 JSONL（唯一持久状态）
  → 配置解析 + CLI 覆盖（+ 警告）
  → 动作/预览分支（--init / --obfuscate-key / --version / --print-request / --dry-run）
  → 输入处理 / 加载消息并应用 [repair]
  → Agent 循环（协调 provider 与 shell；每轮重载 JSONL（磁盘，或 save_context = false 时的内存快照）；非流式或 SSE 流式）
  → stdout 打印用户选择的内容；stderr 打印全部诊断
```

模块边界、依赖方向与详细流程见 [architecture.md](architecture.md)（唯一来源）。硬性约束：`shell.rs` 不依赖 HTTP/JSON/CLI，可独立测试；`loop.rs` 是唯一同时调用 provider 与 shell 的模块；预览复用真实请求构造器，从不执行写回或发送请求。

## 3. 依赖约束

### 3.1 允许的运行时依赖

| crate | 版本 | 特性 | 用途 |
|---|---|---|---|
| `ureq` | 3.x | `default-features = false`，`features = ["rustls", "json"]` | HTTP（阻塞，含 SSE 响应体读取）；**不要使用 `rustls-no-provider`**（缺少根证书会 panic）；`rustls` 目前会引入 `aws-lc-rs` |
| `serde` | 1.x | `features = ["derive"]` | 序列化 |
| `serde_json` | 1.x | `default-features = false`，`features = ["alloc"]` | JSON |
| `argh` | 0.1.x | 默认 | CLI 解析 |
| `anyhow` | 1.x | 默认 | 错误处理 |
| `machine-uid` | 0.6.x | 默认 | 读取本机 `machine_id`（api_key 混淆） |
| `sha2` | 0.11.x | `default-features = false`，`features = ["alloc"]` | SHA-256 |
| `base64` | 0.23.x | `default-features = false`，`features = ["alloc"]` | Base64URL |

**禁止**：`tokio`、`reqwest`、`hyper`、`clap`、`duct`、`ctrlc`/`libc`、任何 agent 框架、任何 shell 探测 crate、向量数据库、会话存储库。

### 3.2 必需的 `Cargo.toml` 配置

```toml
[profile.release]
lto = true
strip = true
codegen-units = 1
```

## 4. 上下文 JSONL 规范

JSONL 是 gish 唯一的持久状态：第 1 行必须是 `role: "system"`，后面是 `user`/`assistant`/`tool`；assistant 的 `tool_calls` 和 `reasoning_content` 必须完整保存与回放；消息层与 `tool_calls`/`function` 对象内的未知 provider 字段原样保留（`#[serde(flatten)] extra`）并在后续请求回放；`[repair]` 控制加载时的自动修复（默认删除确定不可用的内容并原子写回；关闭时以退出码 1 报错且不修改文件）。上下文加载还必须支持**只读模式**，只在内存中应用修复（供 `--dry-run` 使用）。完整格式、字段、修复规则与 system 哈希见 [context.md](context.md)。

### 4.3 `reasoning_content` 回放要求

**事实（不是设计选择）**：在 DeepSeek 思考模式下，携带 `tools` 的请求必须回放每条历史 assistant 消息的完整 `reasoning_content`（即便该轮没有工具调用）；否则可能发生 HTTP 400。

要求：消息结构包含 `reasoning_content: Option<String>`（`skip_serializing_if = "Option::is_none"`）；JSONL 反序列化后它原样进入下一次请求；模型返回 `reasoning_content` 却不保存是实现 bug。

工具 schema 在代码中生成（`tools.rs`），从不存入 JSONL，因此编辑上下文无法扩大模型的能力边界。

### 4.5 初始化

`gish --init` 创建上下文（绝不覆盖已有文件）与 `gish.toml` 模板（已有文件保留并警告）；系统提示词来源与冲突规则见 [cli.md](cli.md)；模板内容见 [config.md](config.md)；默认提示词与工具无关且极简（工具能力来自请求的 `tools` schema），用户可自由编辑第 1 行。`--init` 配置模板中 `[provider]` 只包含三个必要字段、生效且为空，`[runtime]`/`[output]`/`[repair]` 显式写出默认值（包含 `stream = false`）；厂商专属可选字段位于 `templates/providers/`（文档片段，每个文件链接官方文档和验证日期）。

## 5. CLI 接口

CLI 选项、短形式、输入来源、冲突、`--help` 分类、预览模式（`--print-request`、`--dry-run`）、输出与颜色语义、退出码和错误消息全部以 [cli.md](cli.md) 为唯一事实来源。

需求约束：

- 一次运行只接受一种输入来源；`stdout` 只输出用户选择的内容；所有诊断只走 `stderr`；
- 退出码：0=成功（含预览/动作/无待处理输入），1=运行时错误（含流中断），2=配置/用法错误，3=达到 `max_turns`，4=provider 返回非 2xx HTTP；
- 用法错误打印首行错误加一条暗色 `Try 'gish --help' for usage.` 提示（绝不打印完整帮助）；`--init` 提示以 `(see \`gish --help\`)` 结尾；完整帮助只用于 `-h/--help`；
- CLI 输出/工具选项是三态的，可在两个方向上覆盖配置：`--format <text|json|jsonl>`、`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output <off|call_only|all>`、`--tools`/`--no-tools`、`--save`/`--no-save`；对立参数对是用法错误；流式（`-s/--stream` 或 `[output] stream = true`）仅限纯文本，与结构化 JSON/JSONL 输出（`--format json`/`jsonl` 或 `[output] format = "json"`/`"jsonl"`）冲突；`--metadata-output` 要求生效的 `json` 输出；
- `--print-request` 预览当前上下文，不接收输入、不做修复写回；`--dry-run` 包含待处理输入且只在内存中应用修复；两者无副作用，共用真实请求构造器。

## 6. 配置

配置来源/分层、四张表（`[provider]`/`[runtime]`/`[output]`/`[repair]`）字段、透传/headers/endpoint、模板/默认值、shell 路径写回，以及 `api_key` 混淆的格式/算法/威胁模型，全部以 [config.md](config.md) 为唯一事实来源。

需求约束：

- `--config <path>` 只使用内置默认值 + 该文件；否则层次为内置默认值 → 用户配置 → 最近的 `gish.toml`；每个键独立继承与覆盖（空字符串表示“未设置”；布尔值/`max_turns=0` 是真正的覆盖；映射按键合并并浅替换；没有删除语法）；`[runtime]`/`[output]`/`[repair]` 中的未知 section/键或非法值退出 2（未知 `[provider]` 键是透传）；
- 无内置厂商默认值：当运行将要发送请求时，`base_url`（除非设置了 `endpoint`）和 `model` 必填；`reasoning_effort`、`max_tokens`、`thinking` 等是普通透传键，不在 gish 侧校验；`endpoint` 覆盖 `base_url`，且保留 `base_url` 的 query string；
- API key 只从配置读取（无环境变量，无 `--api-key`，从不写入 JSONL/stdout/日志）；明文 key 按 `[runtime] obfuscate_api_key` 混淆并写回提供它的配置文件；缺失 key 退出 2 且不发送请求（无待处理输入不需要 key）；
- `max_turns` 默认 1024（`0` = 无限；防范失控循环）；`max_tool_result_chars` 默认 20000（`0` = 不截断）；`enable_tools = false` 省略 `tools`/`tool_choice` 并退化为纯文本聊天；`save_context` 默认 true（`false` 时本次运行只在内存中进行，不写入任何上下文变更）；`stream` 默认 `false`；CLI 参数可逐键双向覆盖配置（未设置 = 继承）；`--format` 覆盖 `format`，`--tool-output` 覆盖 `tools`，`--color` 覆盖 `color`；
- `[repair] invalid_lines` / `tool_pairing` 默认均为 `true`；关闭时加载以退出码 1 报错且不触碰文件；
- 配置解析器只支持文档所述的单行 TOML 子集（不引入 TOML crate）；不支持的语法带行号报错。

## 7. 输入处理

输入来源（`--input`、位置参数、管道 stdin——恰好一种；已存在文件路径读全文，否则按字面文本）、追加 user 语义、无输入行为以及错误消息见 [cli.md](cli.md)。`--init` 使用相同规则解析系统提示词（`--input` 不能与 `--init` 同用）。`--print-request` 不接受输入；`--dry-run` 接受输入且只在内存中追加。

## 8. Shell 工具契约

唯一的 `shell` 工具 schema（硬编码在 `tools.rs`）、参数与超时语义、合并输出与中间截断、超时杀进程树、shell 解析，以及 PowerShell 5.1 UTF-8 兼容层见 [shell.md](shell.md)。

需求约束：越界的 `timeout_s` 在不运行命令的情况下被拒绝；超时不留下孤儿进程（Unix 自有进程组 + 组杀；Windows `taskkill /T /F`）；非零退出码是普通结果（模型可见），只有参数校验或 spawn 失败才产生错误工具结果；工具描述包含稳定的 `Current shell: <absolute path> (<type>).`；Ctrl+C 无信号处理（后果记录在 [limitations.md](limitations.md)）。

## 9. Provider：OpenAI 兼容格式

### 9.1 请求构造

`POST {endpoint}` 或 `POST {base_url}/chat/completions`（保留 `base_url` 上的 query string）；请求头为 `Authorization: Bearer <api_key>`、`Content-Type: application/json`，外加用户的 `headers`（gish 管理的头名称会被过滤并警告）。请求体包含 gish 持有字段 `model`、`messages`、`stream`（来自生效的流式设置）、`tool_choice: "auto"`、`tools: [shell schema]`（`enable_tools=false` 时省略后两者），并在顶层合并所有 `[provider]` 透传键（例如 `reasoning_effort`、`max_tokens`、`thinking`、`temperature`）。gish 持有的请求体键（`messages`、`tools`、`tool_choice`、`stream`）不能被透传覆盖。请求组装必须是纯函数且单一来源（`build_request_body` + `prepare`），使发送路径与 `--print-request`/`--dry-run` 使用完全相同的构造。

### 9.2 响应解析

- `choices[0].message` 的 `content` / `reasoning_content` / `tool_calls` 原样保存（缺失字段省略）；消息层及 tool-call/function 层的未知字段保存于 `extra`；`tool_calls` 非空时只取第一个，其余忽略并在 stderr 警告。
- `function.arguments` 非法或缺少 `command`：注入工具结果 `gish: invalid tool arguments\n[exit: -1]` 并继续循环，不中止。
- `usage` 同时支持 DeepSeek 顶层 `prompt_cache_hit_tokens`/`prompt_cache_miss_tokens` 与 OpenAI 嵌套 `prompt_tokens_details.cached_tokens`（映射为 hit/miss）。
- HTTP 非 2xx 返回 `ProviderError::Http`（退出 4）；响应非法返回 `ProviderError::Parse`（退出 1）；传输错误退出 1。响应诊断截取前 500 个字符。

### 9.3 流式（SSE）

流式是同步的（基于 `ureq` 的阻塞响应体读取，无异步运行时），且仅限纯文本输出。传输层解析 SSE 行/块（`provider/sse.rs`），把增量（`content`、`reasoning_content`、按 index 分片的 `tool_calls`、`usage`、未知 delta 字段）累积成同样的 `ChatResponse` 形状，并把增量转发给循环/输出接收器。要求：`[DONE]` 可以缺失（EOF 终止）；忽略注释（`: ping`）和非 data 字段；多行 `data:` 拼接；HTTP 200 流中的 `{"error":...}` 块是解析错误（退出 1）；`application/json` 响应回退为普通非流式解析；工具调用缓冲到流结束；中断的流绝不追加部分 assistant 消息；不自动请求 `stream_options`/usage。

## 10. Agent 循环

循环实现与数据流见 [architecture.md](architecture.md)；要求的行为：

- **每轮重载 JSONL** 作为 `messages`（从磁盘，或 `save_context = false` 时的内存快照），确保 `reasoning_content`/`tool_calls`/`extra` 往返每轮真实执行，并与手工编辑保持同步。
- 追加使用 `OpenOptions::append + sync_all`（避免 Windows rename 锁问题）；assistant/tool 行遵循 [context.md](context.md) 格式。
- 流式轮次调用 `provider.chat_stream`，把 `Content`/`Reasoning` 增量转发给 `RunOutput`（管理样式、刷新、换行和已流式内容跟踪）；非流式轮次调用 `provider.chat`；两者为循环剩余部分产生同样的 `ChatResponse` 形状。
- 纯文本回复追加 assistant 行并结束；非空 tool_calls 只执行第一个，追加 assistant(tool_calls) + tool 行并继续。
- 工具禁用（`enable_tools=false` 或 `-nt`）：请求省略 tools，循环一轮后结束；如果服务端仍返回 `tool_calls`，在 stderr 警告并忽略；如果上下文包含旧的 tool 消息，启动时警告（文件不动）。
- 达到正整数 `max_turns` 上限时停止请求；保留现有上下文，stderr 打印最后工具结果摘要与警告，退出 3（JSON/JSONL 模式输出已收集的消息；JSON 在开启 metadata 时还输出 usage）。
- 运行结束时重新加载第 1 行并比较哈希；变化只警告（见 [11](#11-系统完整性检查)）。

## 11. 系统完整性检查

运行开始时记录第 1 行规范 JSON 的 FNV-1a 64 位哈希；结束时重新加载并比较。不一致时，stderr 打印 `gish: system message was modified during this run; review the context file`；不还原也不阻止。机制见 [context.md](context.md)。

理由：Persona Persistence Attacks 论文把“模型修改自己的持久身份文件”视为跨会话攻击面；gish 的单文件架构是其最小化版本，哈希检查只提供**可见性**，而非沙箱。

## 12. 错误处理与输出样式

错误类别、退出码与错误消息以 [cli.md](cli.md)、[context.md](context.md)、[config.md](config.md)、[shell.md](shell.md) 为单一来源。原则：

- 无法继续 → 错误（stderr 红色，非零退出）；可继续/降级/自动修复 → 警告（黄色，通常退出 0，`max_turns` 是退出 3 的例外）；正常结果/状态用默认色；提示与推理用暗色；工具结果用暗灰（比暗色更深，与推理区分）；工具调用用青色；最终回答用默认色。
- 上下文修复遵循 `[repair]` 开关或报错；缺少 `api_key`/`base_url`/`model` 不发送请求；工具执行失败是模型可见的工具结果，而非 stderr 诊断。
- 用法错误打印单行暗色提示而不是完整帮助；`--help` 是唯一打印完整帮助的路径。

## 13. 测试要求

测试分层、覆盖范围与命令见 [testing.md](testing.md)（唯一来源）。最低要求：`shell.rs` 单元测试覆盖截断/超时/杀进程树/非零退出/无输出/命令不存在/越界拒绝；`provider/sse` 与流式传输测试使用 fixture/本地服务器；上下文往返/修复/只读、配置分层/透传/模板解析（包括每个 `templates/providers/*.toml`）、provider fixture、CLI 行为和本地 mock e2e 测试不需要网络；真实 API 集成测试默认关闭。
