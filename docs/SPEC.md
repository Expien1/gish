# gish 实现需求文档

**语言**：Rust（edition 2024+）  
**首要 Provider**：DeepSeek（OpenAI Chat Completions 兼容格式）  
**唯一持久状态**：上下文 JSONL 文件（默认 `gish.jsonl`，`-c/--context` 可改）

本文件定义需求与设计约束；具体契约以各专题文档为唯一来源，本文不重复细节：

| 主题 | 唯一来源文档 |
|---|---|
| CLI 参数、输入、冲突、颜色、退出码与错误信息 | [cli.md](cli.md) |
| 配置查找/字段/模板/模型名称/api_key 混淆 | [config.md](config.md) |
| 上下文 JSONL 格式、修复规则、system 哈希机制 | [context.md](context.md) |
| shell 工具契约、超时、截断、shell 解析 | [shell.md](shell.md) |
| JSON 输出 schema 与过滤规则 | [json.md](json.md) |
| 模块职责、依赖方向、数据流 | [architecture.md](architecture.md) |
| 测试分层与检查命令 | [testing.md](testing.md) |
| 设计来源与取舍理由 | [design-notes.md](design-notes.md) |

## 1. 项目概述

gish 是一个单命令终端 agent harness：持久状态是一个可编辑的纯文本 JSONL 文件；用户（或外部工具）提供输入，执行后模型通过唯一的 `shell` 工具观察或改变环境，gish 把 assistant 消息和 tool 结果追加回同一个 JSONL，最终输出到 stdout。用户保留对 JSONL 的完全编辑权。

**成功标准**：单二进制、零运行时依赖；从敲命令到模型首响的认知摩擦力低；stdout 可被管道消费；在 Linux/macOS/Windows（PowerShell 5.1 与 7+）上 shell 闭环可运行；依赖仅限允许列表。

**非目标（明确不做）**：多 provider 抽象层；流式输出；并行工具调用；内置扩展机制；沙箱/审批流；session 恢复；TUI；自动上下文压缩；AGENTS.md/SYSTEM.md 自动加载；成本/预算控制。

## 2. 架构与数据流

高层数据流：

```text
上下文 JSONL（唯一持久状态）
  → 输入处理 / --init / --obfuscate-key 等动作分支
  → 加载消息并应用 [repair]
  → Agent 循环（provider 与 shell 协调；每轮从磁盘重载 JSONL）
  → stdout 输出用户选择的内容；stderr 输出所有诊断
```

模块边界、依赖方向与详细数据流见 [architecture.md](architecture.md)（唯一来源）。硬性约束：`shell.rs` 不依赖 HTTP/JSON/CLI，可独立测试；`loop.rs` 是唯一同时调用 provider 与 shell 的模块。

## 3. 依赖约束

### 3.1 允许的运行时依赖

| crate | 版本 | feature | 用途 |
|---|---|---|---|
| `ureq` | 3.x | `default-features = false`, `features = ["rustls", "json"]` | HTTP；**不要用 `rustls-no-provider`**（缺 root certs 会 panic）；当前 `rustls` 实际拉入 `aws-lc-rs` |
| `serde` | 1.x | `features = ["derive"]` | 序列化 |
| `serde_json` | 1.x | `default-features = false`, `features = ["alloc"]` | JSON |
| `argh` | 0.1.x | 默认 | CLI 解析 |
| `anyhow` | 1.x | 默认 | 错误处理 |
| `machine-uid` | 0.6.x | 默认 | 读取本机 `machine_id`（api_key 混淆） |
| `sha2` | 0.11.x | `default-features = false`, `features = ["alloc"]` | SHA-256 |
| `base64` | 0.23.x | `default-features = false`, `features = ["alloc"]` | Base64URL |

**禁止引入**：`tokio`、`reqwest`、`hyper`、`clap`、`duct`、任何 agent 框架、任何 shell 检测 crate、向量数据库、session 存储库。

### 3.2 `Cargo.toml` 强制配置

```toml
[profile.release]
lto = true
strip = true
codegen-units = 1
```

实际二进制体积与 `cargo tree` 依赖数记录在 [README](../README.md#构建与度量)（含 SPEC 依赖数目标无法达成的偏差记录）。

## 4. 上下文 JSONL 规范

JSONL 是 gish 唯一持久状态：第 1 行必须是 `role: "system"`，后续为 `user`/`assistant`/`tool`；`assistant` 的 `tool_calls` 与 `reasoning_content` 必须完整保留并回传；`[repair]` 控制加载时的自动修复（默认删除确定不可用的内容并原子写回，关闭则报错退出 1 且不改文件）。完整格式、字段、修复规则与 system 哈希机制见 [context.md](context.md)。

### 4.3 `reasoning_content` 硬性回传要求

**事实（非设计选择）**：DeepSeek 思考模式下，携带 `tools` 参数的请求中，历史每条 assistant 消息的 `reasoning_content` 必须完整回传（即使该轮未调用工具）；否则可能 HTTP 400。

要求：消息结构包含 `reasoning_content: Option<String>`（`skip_serializing_if = "Option::is_none"`）；JSONL 反序列化后原样放入下一次请求；模型返回了但未保存属于实现 bug。

工具 schema 由代码生成，不进入 JSONL，用户不能通过编辑上下文扩大模型能力边界。

### 4.5 初始化

`gish --init` 生成上下文（不覆盖已存在文件）与 `gish.toml` 模板（存在则保留并提示警告），system 提示词来源与冲突规则见 [cli.md](cli.md)；模板字段与默认值见 [config.md](config.md)；默认提示词为工具无关的极简提示（工具能力由请求的 `tools` schema 表达），用户可自由编辑第一行。

## 5. CLI 接口

CLI 参数、简写、输入来源、动作参数（`--init`/`--obfuscate-key`）与运行参数的冲突、`--help` 结构、输出与颜色语义、退出码与错误信息均以 [cli.md](cli.md) 为唯一来源。

需求约束：一次运行只接受一种输入来源；`stdout` 只输出用户选择的内容；所有诊断只写 `stderr`；退出码 0=成功、1=运行时错误、2=配置/使用错误、3=达到 `max_turns` 上限、4=Provider HTTP 非 2xx。

## 6. 配置

配置来源与层级、四表（`[provider]`/`[runtime]`/`[output]`/`[repair]`）字段、模板与默认值、shell 路径写回、模型名称与 `reasoning_effort` 映射、`api_key` 混淆格式/算法/威胁模型均以 [config.md](config.md) 为唯一来源。

需求约束：

- `--config <path>` 指定文件时只用内置默认值 + 该文件；否则按“内置默认值 → 用户配置 → 最近项目 `gish.toml`”逐级覆盖；未知字段/非法值退出 2。
- API key 只从配置读取（不读环境变量，不提供 `--api-key`，不写入 JSONL/stdout/日志）；明文 key 默认按 `[runtime] obfuscate_api_key` 混淆写回提供该 key 的配置文件；缺 key 退出 2 且不发起请求（无待处理输入时不要求 key）。
- `max_turns` 默认 0（无限）；`enable_tools = false` 时请求不发 `tools`/`tool_choice` 并退化为纯文本聊天。
- `[repair] invalid_lines` / `tool_pairing` 默认均 `true`；关闭时加载阶段报错退出 1，不修改文件。

## 7. 输入处理

输入来源（`--input`、位置参数、管道 stdin 三选一，已存在文件路径读全文否则按字面文本）、追加 user 消息语义、无输入时处理与错误信息见 [cli.md](cli.md)。`--init` 的 system 提示词来源使用相同规则（`--input` 不可与 `--init` 同用）。

## 8. Shell 工具契约

唯一工具 `shell` 的 schema（硬编码）、参数与超时语义、输出合并与中间截断、超时杀进程树、shell 解析与 PowerShell 5.1 UTF-8 兼容层见 [shell.md](shell.md)。

需求约束：`timeout_s` 越界时拒绝执行且不运行命令；超时无孤儿进程；非零退出码是正常结果（模型可见），仅参数校验或 spawn 失败返回错误 tool result；工具 description 附稳定的 `Current shell: <绝对路径> (<类型>).`。

## 9. Provider：OpenAI 兼容格式

### 9.1 请求构造

`POST {base_url}/chat/completions`，请求体包含 `model`、`messages`、`stream: false`、`tool_choice: "auto"`、`tools: [shell schema]`（`enable_tools=false` 时省略 `tools`/`tool_choice`），以及可选的 `reasoning_effort` 与 `max_tokens`（配置有值才传）。

**不传** `temperature`、`presence_penalty`、`frequency_penalty`（DeepSeek 思考模式下不生效）；**不传** `thinking`（非 OpenAI Chat Completions 字段）。`tool_calls[0].function.arguments` 是 JSON 字符串，需要解析。

### 9.2 响应解析

- `choices[0].message` 的 `content` / `reasoning_content` / `tool_calls` 按原样保存（缺失字段省略）；`tool_calls` 非空时只取第一个，其余忽略并在 stderr 警告。
- `function.arguments` 解析失败或缺少 `command`：回注 tool result `exit_code: -1\nstderr: gish: invalid tool arguments`，继续循环，不中断。
- `usage` 同时支持 DeepSeek 顶层 `prompt_cache_hit_tokens`/`prompt_cache_miss_tokens` 与 OpenAI 嵌套 `prompt_tokens_details.cached_tokens`（映射为 hit/miss）。
- 非 2xx 返回 `ProviderError::Http`（退出码 4）；响应不合法返回 `ProviderError::Parse`（退出码 1）；传输错误退出码 1。响应体诊断截取前 500 字符。

## 10. Agent 循环

循环实现与数据流见 [architecture.md](architecture.md)；必须满足的行为约束：

- **每轮从磁盘重新加载 JSONL** 作为 `messages`，保证 `reasoning_content`/`tool_calls` 往返每轮都真实执行并与手工编辑一致。
- 追加统一通过 `OpenOptions::append + sync_all`（避免 Windows rename 文件锁）；assistant/tool 行按 [context.md](context.md) 格式写入。
- 纯文本回复追加 assistant 行后结束；tool_calls 非空时只执行第一个，追加 assistant(tool_calls) + tool 行后进入下一轮。
- 工具禁用（`enable_tools=false` 或 `-nt`）时：请求不带 tools、循环一轮结束；若服务端仍返回 `tool_calls`，stderr 警告并忽略；若上下文含旧工具消息，启动时警告（不改文件）。
- 达到正整数 `max_turns` 上限时不再请求；已产生的上下文保留，stderr 给出最后 tool result 摘要与警告，退出码 3（JSON 模式输出已收集的 messages/usage）。
- 运行结束时重新加载首行 system 比较哈希，变更仅警告（见 [11](#11-system-完整性检查)）。

## 11. System 完整性检查

运行开始记录首行 system 消息规范化 JSON 的 FNV-1a 64 位哈希，结束时重新加载比较；不一致时 stderr 警告 `gish: system message was modified during this run; review the context file`，不还原、不阻止。机制见 [context.md](context.md)。

设计理由：Persona Persistence Attacks 论文将“模型修改自身持久化身份文件”视为跨 session 攻击面；gish 的单文件架构是最小化版本，哈希检查只提供**可见性**而非沙箱。

## 12. 错误处理

错误分类、退出码与错误信息以 [cli.md](cli.md)、[context.md](context.md)、[config.md](config.md)、[shell.md](shell.md) 为唯一来源。原则：

- 无法继续→错误（stderr 红色，非零退出）；可继续/降级/自动修复→警告（黄色，通常退出 0，`max_turns` 例外为退出 3）；正常结果/状态为默认色；附属提示为暗色。
- 上下文修复按 `[repair]` 开关执行或报错；缺 `api_key` 不发起请求；工具执行失败属于模型可见 tool 结果而非 stderr 诊断。

## 13. 测试要求

测试分层、覆盖范围与检查命令见 [testing.md](testing.md)（唯一来源）。最低要求：`shell.rs` 具备覆盖截断/超时/非零退出/无输出/命令不存在/越界拒绝的单元测试；上下文往返、修复开关、配置层级、provider fixture、CLI 与本地 mock 端到端测试不依赖网络；真实 API 集成测试默认门控跳过。
