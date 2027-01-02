# 架构与数据流

需求见 [SPEC.md](SPEC.md)。本文覆盖模块边界、依赖方向与当前运行流程；设计理由见 [design-notes.md](design-notes.md)。

## 模块职责

```text
src/
  main.rs                  编排：动作模式（--init/--obfuscate-key/--version/--help）、
                           预览（--print-request/--dry-run）、正常运行流程、配置警告、
                           密钥/shell 解析、输出打印、退出码
  cli.rs                   Args、帮助文本、冲突规则、UiError
  input.rs                 输入收集（--input / 位置参数 / stdin）、BOM 去除
  output.rs                输出接收器（OutputOptions、JsonCollector、RunOutput、流式增量方法、
                           emit_stdout）、JSON 输出格式化、预览打印、请求头打码
  config/
    mod.rs                 配置类型、默认值、分层解析、应用、provider 警告
    parse.rs               手写 TOML 子集解析器（有类型字段、透传值、headers）
    template.rs            `gish --init` 配置模板生成/写入（必要的 provider 字段为空）
    write.rs               保留行结构的 shell/api_key 写回
    paths.rs               项目/用户配置查找
    tests.rs               配置单元测试
  context.rs               JSONL 解析/追加/初始化、ContextStore（磁盘或内存快照）、自动修复（只读与写回两种模式）、system 哈希
  secret.rs                绑定本机的 api_key 混淆/解密（仅用 std/sha2/base64/machine-uid）
  shell.rs                 shell 解析、命令执行、超时杀进程树、输出截断、
                           模型可见的 shell 描述、ShellOutput
  tools.rs                 硬编码的 `shell` 工具 schema 与参数解析
  provider/
    mod.rs                 Provider trait（chat + chat_stream）及 ChatRequest/ChatResponse/ProviderError
    openai_compat.rs       请求组装（透传 + 有类型字段 + gish 持有字段）、PreparedRequest、
                           保留未知字段的响应解析、HTTP 传输、
                           带 JSON 回退的阻塞式 SSE 读取
    sse.rs                 纯 SSE 行/块解析、增量合并与 SseAccumulator
  loop.rs                  Agent 循环；向 RunOutput 发出事件；唯一同时调用 provider + shell 的模块
  types.rs                 Message（带透传 `extra`）、ToolCall、FunctionCall、Usage
  style.rs                 可选 ANSI 着色
```

依赖方向（单向、无环）：

```text
main -> {cli, input, output, config, context, provider, secret, loop, shell, style, tools, types}
loop -> {config, context, output, provider, shell, style, tools, types}
provider -> {tools, types}
input -> {cli, context}
output -> {config, provider, style, types}
cli -> {config, style}
shell -> (仅 std)         （不依赖 HTTP / JSON / CLI / types；可独立测试）
context -> types
secret -> (仅第三方 crate)
style -> config             （仅复用 ColorChoice 枚举）
```

## 一次运行的数据流

```text
main: 解析配置（--config/默认层），应用 --no-tools，解析颜色样式，打印配置警告
      （生效流式时抑制 stream_options 警告）
  ├─ --version / --help / 动作与预览冲突检查：有冲突提前退出（错误 + 提示）
  ├─ --init：解析系统提示词（位置参数/stdin/默认）并创建上下文 + 配置模板；退出
  ├─ --obfuscate-key：混淆配置中的明文 api_key 并写回来源文件；退出
  ├─ 检查上下文文件存在
  ├─ --print-request：要求 base_url/endpoint + model；以禁用修复方式加载上下文；
  │                   通过共享的 prepare_preview 构造 PreparedRequest（占位 key）；打印；退出
  ├─ --dry-run：收集输入；要求 base_url/endpoint + model；以只读方式加载上下文并应用 [repair]
  │             （内存中修复 + 警告）；在内存中追加输入/待处理 user；准备/打印；退出
  ▼
正常运行：计算生效的 format/stream/thinking/metadata/tools（CLI 三态覆盖配置），拒绝 JSON+stream，校验 --metadata-output 需要 JSON
  ├─ gather_input（--input / 位置参数 / 管道 stdin 三选一）
  ├─ 有输入：要求 api_key（按开关解密或混淆+写回）→ 要求 base_url/model
  │           → 解析 shell 并写回绝对路径 → 追加 user 行（save_context = false 时只留在内存）
  └─ 无输入：context::load（应用 [repair] 或报错）→ 末尾是 user 则继续，否则提示并退出 0
  ▼
loop::run
  ├─ 初始加载：记录首条 system 消息哈希；工具禁用但存在工具历史时警告
  ├─ 每轮：重载 JSONL（磁盘，或 save_context = false 时的内存快照；应用 [repair]）-> 构造 ChatRequest（stream 标志来自 output）
  │    ├─ 非流式：provider.chat(request)
  │    └─ 流式：provider.chat_stream(request, |delta| 把 Content/Reasoning 增量转发给 RunOutput)
  │               然后 output.finish_response()（关闭样式、结尾换行）
  │    ├─ 追加 assistant 行（模型生成的消息，含未知 extra 字段）
  │    ├─ 工具禁用：警告/忽略意外的 tool_calls，以文本回复结束
  │    ├─ 无 tool_calls：以文本回复结束
  │    └─ 有 tool_calls：取第一个 -> shell::run -> 追加 tool 行 -> 下一轮
  └─ 结束时重新加载首行并比较哈希；不一致则在 stderr 警告
  ▼
main: stdout 只输出用户选择的内容（JSON 对象、JSONL 行，或尚未流式打印的最终文本）；
      stderr 输出全部诊断；把结果映射为退出码（见 [cli.md](cli.md#退出码)）
```

## 结构约定

- 每轮重载 JSONL（从磁盘，或 `[runtime] save_context = false` 时的内存快照；没有跨运行缓存）；修复规则见 [context.md](context.md#上下文自动修复删除优先)。
- `shell.rs` 只依赖标准库；超时/截断/进程树逻辑可独立测试。
- `tools.rs` 持有硬编码的 `shell` 工具 schema/参数解析；`provider/` 只处理传输。
- 请求组装是纯函数且单一来源：`build_request_body`（透传 → gish 持有）与 `OpenAiCompat::prepare`（端点 + 有序请求头 + 请求体）由真实发送路径和两种预览模式共用，因此预览不会与实际发送内容产生偏差。
- `output.rs` 中的 `RunOutput` 持有所有 stdout/JSON 收集与流式增量状态；`loop.rs` 只发出事件（`reasoning`、`content`、`tool_call`、`tool_result`、`usage`、`message`），因此输出模式不在循环内部产生分支。
- 配置警告是合并后配置上的纯函数（`filter_managed_headers`、`provider_warnings`），在 `LoadedConfig::warnings` 中收集一次并由 `main` 打印。
- 每一层消息嵌套（`Message`、`ToolCall`、`FunctionCall`）上的未知 provider 字段都通过 `#[serde(flatten)] extra` 保留并原样回放。
- 预览路径共用 `prepare_preview`，从不调用密钥/shell 写回或上下文追加；`--dry-run` 使用只读上下文加载器。
