# 架构与数据流

权威需求见 [SPEC.md](SPEC.md)。本文件解释模块边界与一次运行的数据流。

## 模块职责

```text
src/
  main.rs                  CLI 解析、输入来源合并、退出码映射、配置错误处理
  config.rs                配置文件加载与逐级覆盖（[provider]/[runtime]/[output] 表）、shell 路径写回、模板生成
  context.rs               上下文 JSONL 解析/追加/初始化、工具配对自动修复、system 哈希
  shell.rs                 shell 解析（配置/探测 -> 绝对路径 + 类型）、命令执行、超时杀进程树、输出截断、模型可见 shell 描述
  provider/
    mod.rs                 Provider trait 与 ChatRequest/ChatResponse/ProviderError
    openai_compat.rs       OpenAI 兼容请求构造、响应解析、shell 工具 schema
  loop.rs                  Agent 循环；唯一同时调用 provider 与 shell 的模块；按 OutputOptions 实时输出纯文本或收集 JSON 消息/usage
  types.rs                 Message、ToolCall、ShellOutput、Usage
```

依赖方向（单向，无环）：

```text
main -> {config, context, provider, loop, types}
loop -> {config, context, provider, shell, types}
main -> shell（启动时解析一次，传给 loop 与 provider 的工具描述）
provider -> types
shell -> types           （不依赖 HTTP / JSON / CLI，可独立测试）
context -> types
config  无内部依赖
```

## 一次运行的数据流

```text
gish.jsonl（或 -c 指定文件）
  │ context::load（第 1 行必须是 system；其余 system 行忽略并警告；首行后非法行删除并写回；tool 配对缺失自动删除另一半并写回）
  ▼
main: 收集输入来源（--input / 位置参数 / 管道 stdin；已有文件路径读取全文）；解析 shell 并将绝对路径写回 [runtime]；合并 CLI 与 [output] 的输出选项
  │ 有输入 -> 追加一条 user 行；无输入 -> 末尾 role 为 user 则视为待处理，否则退出 0
  ▼
要求配置中的 api_key（缺失则退出 2，不写文件、不发请求；不读环境变量）
  ▼
loop::run
  ├─ 记录首条 system 消息哈希
  ├─ 每轮：从磁盘重新加载 JSONL -> provider.chat -> 追加 assistant 行
  │    ├─ 无 tool_calls：追加 assistant 文本行后结束
  │    └─ 有 tool_calls：只取第一个 -> shell::run -> 追加 tool 行 -> 下一轮
  └─ 结束时重新加载首行比较哈希，不一致则 stderr 警告
  ▼
main: stdout 只输出用户选择的内容（默认最终文本；--show-*/--json 按需扩展）；stderr 输出全部诊断；按结果映射退出码
```

## 关键设计决定

- 每轮从磁盘重载 JSONL：`reasoning_content`/`tool_calls` 的序列化路径每轮都被真实测试，且与用户手工编辑保持一致。加载时自动删除确定不可用的内容（首行后非法行、缺失配对的 `tool_calls`/`tool` 行；规则见 [context.md](context.md#上下文自动修复删除优先)）。
- `shell.rs` 只依赖 `types.rs`，用 `cargo test` 即可验证超时、截断、进程树清理。
- 配置解析不引入 TOML crate：只支持有限子集（`[provider]`/`[runtime]`/`[output]` 三表 + 字符串/布尔/非负整数），手写解析器更小、更可预测。
- 追加使用 `OpenOptions::append + sync_all`：避免 Windows 上 rename 的文件锁问题。
- 超时清理：Unix 用独立进程组（`process_group(0)` + `kill -KILL -pgid`），Windows 用 `taskkill /T /F /PID`。
- 输出读取：stdout/stderr 各自通过线程读取并送入同一 channel，实现合并；主线程在进程结束后限时排空，避免后台子进程持有管道导致挂起。

## 退出码映射

见 [cli.md](cli.md#退出码)。`ProviderError::Http` -> 4；`ProviderError::Parse/Transport` 与其他运行时错误 -> 1；配置/API key/输入冲突 -> 2；达到配置的正整数 `max_turns` 上限 -> 3。
