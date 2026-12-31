# 架构与数据流

权威需求见 [SPEC.md](SPEC.md)。本文件说明模块边界与一次运行的数据流。

## 模块职责

```text
src/
  main.rs                  CLI 解析、动作模式（--init/--obfuscate-key）、输入来源合并、配置/密钥/修复开关映射、退出码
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
main -> {config, context, provider, secret, loop, shell, style, types}
loop -> {config, context, provider, shell, style, types}
provider -> types
shell -> types              （不依赖 HTTP / JSON / CLI，可独立测试）
context -> types
secret -> (仅三方库)
config -> style             （仅复用 ColorChoice 枚举）
```

## 一次运行的数据流

```text
main: 解析配置（--config/默认层级）并合并 CLI 输出/工具覆盖；检查上下文文件存在
  ├─ --init：解析 system 提示词（位置参数/stdin/默认）并创建上下文+配置模板；退出
  ├─ --obfuscate-key：混淆配置中的明文 api_key 并写回来源文件；退出
  ├─ --version / --help：直接退出
  ▼
gather_input（--input / 位置参数 / 管道 stdin 三选一）
  ├─ 有输入：解析 api_key（解密或按开关混淆写回）→ 解析 shell 并写回绝对路径 → 追加 user 行
  └─ 无输入：context::load（按 [repair] 自动修复或报错）→ 末尾为 user 则继续，否则提示并退出 0
  ▼
loop::run
  ├─ 初始加载：记录首条 system 哈希；工具禁用但含工具历史时警告
  ├─ 每轮：从磁盘重载 JSONL（应用 [repair]）-> provider.chat -> 追加 assistant 行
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
