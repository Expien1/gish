# 架构与数据流

权威需求见 [SPEC.md](SPEC.md)。本文件说明模块边界与一次运行的数据流。

## 模块职责

```text
src/
  main.rs                  CLI 解析、输入来源合并、配置/密钥/修复开关的映射、退出码
  config.rs                配置文件加载与逐级覆盖（[provider]/[runtime]/[output]/[repair]）、模板生成、写回 shell/api_key
  context.rs               JSONL 解析/追加/初始化、自动修复与开关、system 哈希
  secret.rs                api_key 本机混淆/解密（仅依赖 std/sha2/base64/machine-uid）
  shell.rs                 shell 解析、命令执行、超时杀进程树、输出截断、模型可见 shell 描述
  provider/
    mod.rs                 Provider trait 与 ChatRequest/ChatResponse/ProviderError
    openai_compat.rs       OpenAI 兼容请求构造、响应解析、shell 工具 schema
  loop.rs                  Agent 循环；唯一同时调用 provider 与 shell 的模块
  types.rs                 Message、ToolCall、ShellOutput、Usage
  style.rs                 可选 ANSI 着色
```

依赖方向（单向无环）：

```text
main -> {config, context, provider, loop, shell, style, types}
loop -> {config, context, provider, shell, style, types}
provider -> types
shell -> types              （不依赖 HTTP / JSON / CLI，可独立测试）
context -> types
secret -> (仅三方库)
config -> style             （仅复用 ColorChoice 枚举）
```

## 一次运行的数据流

```text
上下文 JSONL（默认 gish.jsonl）
  │ context::load（首行必须 system；非首行 system 忽略并警告；按 [repair] 开关自动删除非法行/坏配对并写回，或报错退出 1）
  ▼
main: 收集输入（--input / 位置参数 / 管道 stdin）；解析配置并合并 CLI 覆盖；解析 shell 并写回绝对路径
  │ 有输入 -> 追加 user 行；无输入 -> 末尾 role 为 user 则视为待处理，否则退出 0
  ▼
解析 api_key（带 gish-enc: 前缀则解密；明文按开关混淆写回；缺失则退出 2，不写文件、不发请求）
  ▼
loop::run
  ├─ 记录首条 system 消息哈希
  ├─ 每轮：从磁盘重载 JSONL -> provider.chat -> 追加 assistant 行
  │    ├─ 无工具：忽略异常 tool_calls（警告）后按文本回复结束
  │    ├─ 无 tool_calls：追加 assistant 文本行后结束
  │    └─ 有 tool_calls：只取第一个 -> shell::run -> 追加 tool 行 -> 下一轮
  └─ 结束时重新加载首行比较哈希，不一致则 stderr 警告
  ▼
main: stdout 只输出用户选择的内容；stderr 输出全部诊断；按结果映射退出码（见 [cli.md](cli.md#退出码)）
```

## 关键设计决定

- 每轮从磁盘重载 JSONL：让 `reasoning_content`/`tool_calls` 的往返每轮都被真实执行，并与用户手工编辑保持一致；修复规则见 [context.md](context.md#上下文自动修复删除优先)。
- `shell.rs` 只依赖 `types.rs`，可独立测试超时、截断、进程树清理。
- 配置解析不引入 TOML crate：手写解析器只支持有限子集（四个表 + 字符串/布尔/非负整数），更小且可预测。
- 追加用 `OpenOptions::append + sync_all`，避免 Windows 上 rename 的文件锁问题。
- stdout/stderr 各由线程读入同一 channel 合并；主线程限时排空，避免后台子进程持有管道导致挂起。
- CLI `-nt` 在解析前映射为 `--no-tools`（argh 短选项只支持单字符）。
