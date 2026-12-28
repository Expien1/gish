# gish

单命令终端 agent harness：唯一持久状态是可编辑的纯文本 `context.jsonl`，模型通过唯一工具 `shell` 观察或改变环境，最终文本打印到 stdout。

需求文档：[SPEC.md](SPEC.md)。模块与数据流：[docs/architecture.md](docs/architecture.md)。

## 快速开始

```bash
cargo build --release

# 1. 初始化上下文模板（写入极简 system prompt，可自由编辑）
gish --init --context-file context.jsonl

# 2. 发起一次任务（位置参数 / --input-file / 管道 stdin 三选一）
export DEEPSEEK_API_KEY=sk-...
gish --context-file context.jsonl "列出当前目录的 .rs 文件"
# 或 gish --context-file context.jsonl --input-file prompt.txt
# 或 echo "解释这个项目" | gish --context-file context.jsonl
```

stdout 只输出模型最终文本，可直接管道消费；所有诊断、警告、进度写入 stderr。模型可多轮调用 `shell`（上限 `MAX_TURNS = 16`），每次 assistant 与 tool 消息都会追加回同一个 JSONL。

## 文档索引

| 文档 | 内容 |
|---|---|
| [docs/cli.md](docs/cli.md) | 命令行参数、输入来源优先级、退出码 |
| [docs/config.md](docs/config.md) | 配置文件层级、字段、API key |
| [docs/context.md](docs/context.md) | JSONL 格式、追加语义、system 哈希检查 |
| [docs/shell.md](docs/shell.md) | shell 工具契约、超时、截断、跨平台检测 |
| [docs/architecture.md](docs/architecture.md) | 模块职责、依赖方向、agent 循环 |
| [docs/testing.md](docs/testing.md) | 单元/CLI/集成测试与检查命令 |
| [SPEC.md](SPEC.md) | 权威需求与完成定义 |

## 构建与度量

- 依赖：直接运行时依赖 5 个（`ureq` 3.x `rustls`+`json`、`serde`、`serde_json`、`argh`、`anyhow`），无禁止列表中的 crate。
- `cargo tree -e normal --prefix none | sed 's/ v[0-9].*//' | sort -u` 实测：**35** 个唯一 crate（含 `gish` 自身与 6 个 proc-macro/derive：`argh_derive`、`serde_derive`、`syn`、`proc-macro2`、`quote`、`unicode-ident`）；剥离 proc-macro 后为 **28** 个运行时 crate。
- `cargo tree` 实测说明：ureq 3.6.1 的 `rustls` feature 实际拉入 `aws-lc-rs`/`aws-lc-sys` 而非 `ring`，且 `rustls` + `webpki-roots` 本身带约 20 个传递 crate，因此 SPEC 中“传递依赖个位数 / 去重后 ≤ 10”的目标在当前允许依赖集合内无法达成；未引入任何禁止依赖，按允许列表实现并在此记录偏差。
- release 二进制（Windows x86_64 MSVC，`lto=true, strip=true, codegen-units=1`）：`ls -lh target/release/gish.exe` = **3.2M**（连同 `gish.pdb` 2.4M；Unix 平台请以当地 `ls -lh target/release/gish` 为准）。
- 单元测试与 CLI 测试：`cargo test` 全部通过（29 个单元测试 + 9 个 CLI 测试；集成测试默认跳过）。

## 真实运行示例

环境未提供 `DEEPSEEK_API_KEY`，因此以下为一次完整 shell 闭环的预期形态（结构与 gish 写入的字段完全一致；可用 [docs/testing.md](docs/testing.md#集成测试门控消耗-api-配额) 中的门控集成测试实际跑通并验证）。

```bash
$ gish --init --context-file ctx.jsonl
$ gish --context-file ctx.jsonl "列出当前目录的 .rs 文件"
src/main.rs
src/config.rs
...
```

运行前 `ctx.jsonl`（1 行）：

```json
{"role":"system","content":"You are gish, a terminal agent. ..."}
```

运行后新增的行（diff 摘要，具体 reasoning 文本由模型返回）：

```text
+ {"role":"user","content":"列出当前目录的 .rs 文件"}
+ {"role":"assistant","content":null,"reasoning_content":"...","tool_calls":[{"id":"call_xxx","type":"function","function":{"name":"shell","arguments":"{\"command\":\"...\"}"}}]}
+ {"role":"tool","tool_call_id":"call_xxx","content":"exit_code: 0\nstdout:\n...\n[exit 0, 0.1s]"}
+ {"role":"assistant","content":"...","reasoning_content":"..."}
```

要真实验证（含第二轮请求成功的 `reasoning_content` 回传）：

```bash
GISH_INTEGRATION=1 DEEPSEEK_API_KEY=... cargo test --test integration -- --nocapture
```

## 已知风险与边界

- 模型可通过 shell 修改 JSONL 中的 system 消息；gish 在运行结束时比较 system 哈希，仅在 stderr 警告，**不阻止、不还原**。用户风险自担，下一次运行前请检查警告。
- `MAX_TURNS = 16`、`DEFAULT_TIMEOUT_S = 600`、`MAX_TIMEOUT_S = 3600`、`OUTPUT_MAX_CHARS = 100_000` 均为代码常量，不可配置；模型陷入循环时只能 kill 进程或等待上限。
- v1 不支持并行工具调用：模型一次返回多个 `tool_calls` 时只执行第一个，其余忽略并在 stderr 警告。
- v1 不做流式输出：长响应用户看不到中间进度。
- 达到 `MAX_TURNS` 时最后一条 tool result 已完整保存在 JSONL 中，不再重复追加摘要；摘要同时打印到 stderr。
- Windows PowerShell 5.1 与 7+ 均按同一契约实现（`taskkill /T /F /PID` 杀进程树），本仓库在 Windows（Git Bash + PowerShell）上完成测试；Linux/macOS 路径（`$SHELL`、`process_group` + `kill -KILL -pgid`）已实现但未在本机实跑，需在对应平台执行 `cargo test` 验证。
