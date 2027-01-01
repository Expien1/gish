# 测试与检查

## 命令

```bash
cargo test                                              # 单元 + CLI + 本地 mock 端到端，不消耗 API 配额
cargo build                                             # 期望零警告
cargo build --release
GISH_INTEGRATION=1 DEEPSEEK_API_KEY=... cargo test --test integration -- --nocapture   # 真实 API 循环（门控）
```

可选风格检查（测试不强制）：`cargo clippy --all-targets`、`cargo fmt --check`。

## 测试分层

共享集成辅助代码位于 `tests/common/mod.rs`（`MockServer`，支持 JSON/SSE content type 并完整捕获请求头；临时目录、gish 运行器、消息辅助函数）。

- **单元测试**（`src/*.rs` 内的 `#[cfg(test)]`）
  - `config`：TOML 子集值解析（字符串/布尔/数字/数组/内联表与被拒绝的语法）、有类型字段、扁平透传键与 `headers`、gish 持有/保留键警告、分层/继承（空字符串不清空，布尔/`max_turns=0` 覆盖，headers/body-extras 合并与浅替换）、endpoint 覆盖、`gish.toml`/`--config` 查找与 `-f` 隔离、字段默认值/非法值、`--init` 模板内容与写回时保留其他内容、`api_key` 来源跟踪、每个 `templates/providers/*.toml` 的解析。
  - `context`：消息往返（`reasoning_content`/`tool_calls`/未知 `extra` 字段）、首行 system 约束、非法行与工具配对修复及 `[repair]` 关闭时报错不改文件、只读加载（内存修复，文件不动）、追加、system 哈希。
  - `secret`：往返、异机不可恢复、不同盐产生不同密文、畸形字符串被拒绝。
  - `tools`：shell 工具 schema 形状/`shell_info`、非法参数降级。
  - `provider/sse`：SSE 行变体（`data:`、`[DONE]`、注释/其他字段）、块解析错误与流中 `error` 块、增量累积（文本/推理、按 index 分片的工具调用及 call/function 额外字段、usage、未知字段合并规则、空内容处理、`role` 不进入 extras）。
  - `provider/openai_compat`：文本/工具调用/并行调用解析、消息/工具调用/函数的未知字段保留、缓存字段（DeepSeek + OpenAI 嵌套）、请求体形状（透传合并、gish 持有优先级、`enable_tools`、`stream` 标志）、`chat_endpoint`（覆盖、尾斜杠、query）、`prepare`（URL/请求头顺序/端点）、针对本地一次性服务器的 `chat_stream`（文本/推理、分片工具调用、JSON 回退、HTTP 与流中错误）以及强制 `stream:false` 的 `chat`。
  - `output`：请求头打码规则。
  - `style`：TTY/`NO_COLOR`/`TERM=dumb` 判断、着色包装。
  - `shell`：解析/探测、模型描述、截断与完整输出文件、超时杀进程树、非零退出、合并 stderr、越界 `timeout_s` 不执行、PowerShell 5.1 UTF-8。
- **`tests/cli.rs`**：无网络 CLI 行为——版本/帮助（分类、`-s`）、`--init`（系统提示词来自文本/文件/stdin、模板断言、选项冲突、提示而非完整帮助）、输入来源与多来源拒绝、缺失 `base_url`/`model`/`api_key`、`--obfuscate-key`、`--dry-run` 冲突、配置错误处理、`[repair]` 关闭报错、输出格式/颜色检查、用法错误提示行为。
- **`tests/mock_e2e.rs`**：本地 mock Chat Completions/SSE 服务器（0 token）——默认无限轮与 `max_turns`、工具调用与结果注入、`reasoning_content` 回放、JSON/纯文本输出、颜色（暗色推理、暗灰工具结果、青色命令）、配置覆盖、透传字段/请求头/警告、响应额外字段经由 JSONL 往返、密钥混淆写回与请求头明文、`-nt/--no-tools`、工具禁用时的意外工具调用与旧工具历史警告、上下文修复、endpoint 覆盖与 `base_url` query、`--print-request` 与 `--dry-run` 预览（不写文件/不联网）、流式端到端（`-s`/配置下的文本+推理、分片工具调用后第二轮、JSON 回退、缺失 `[DONE]`、流中错误且不追加上下文、流式冲突/预览体现 stream、`stream_options` 警告抑制）。
- **`tests/integration.rs`**：仅当 `GISH_INTEGRATION=1` 时运行；测试 harness 把 `DEEPSEEK_API_KEY` 写入临时 `gish.toml`（gish 本身不读环境变量），然后跑通 `--init` → 输入 → 工具调用循环，并检查 JSON 输出与 JSONL。

测试通过不代表完整的平台覆盖：Linux/macOS 代码路径已实现，但本仓库的测试环境为 Windows。
