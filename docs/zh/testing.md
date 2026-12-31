# 测试与检查

## 命令

```bash
cargo test                                              # 单元 + CLI + 本地 mock 端到端，不消耗 API 配额
cargo clippy --all-targets -- -D warnings
cargo fmt --check
cargo build --release
GISH_INTEGRATION=1 DEEPSEEK_API_KEY=... cargo test --test integration -- --nocapture   # 真实 API 闭环（门控）
```

## 测试分层

- **单元测试**（`src/*.rs` 内 `#[cfg(test)]`）
  - `shell`：解析/探测、模型描述、截断与完整输出文件、超时杀进程树、非零退出、stderr 合并、`timeout_s` 越界不执行、PowerShell 5.1 UTF-8。
  - `context`：消息往返（`reasoning_content`/`tool_calls`）、首行 system 约束、非法行与工具配对修复及 `[repair]` 关闭时报错不改文件、追加、system 哈希。
  - `secret`：混淆往返、异机不可恢复、盐不同密文不同、畸形串拒绝。
  - `provider/openai_compat`：文本/工具调用/并行调用解析、非法 arguments 降级、DeepSeek 与 OpenAI 缓存字段、请求体形状（`enable_tools` 有无 tools、不含 `temperature`/`thinking`）。
  - `config`：四表解析、层级覆盖、项目配置向上查找、`gish.toml`/`--config`、各字段默认值与非法值、模板与写回保留其它内容、`api_key` 来源追踪。
  - `style`：颜色模式解析、TTY/`NO_COLOR`/`TERM=dumb` 判断。
- **`tests/cli.rs`**：无网络 CLI 行为——版本/帮助、初始化（system 提示词来自文本/文件/stdin）与参数冲突、输入来源、多来源拒绝、配置错误、缺 key、`-nt`、`--obfuscate-key`、`[repair]` 关闭报错不改文件、输出格式/颜色校验。
- **`tests/mock_e2e.rs`**：本地 mock Chat Completions 服务器（0 token）——默认无限轮与 `max_turns`、工具调用与回注、`reasoning_content` 回传、JSON/纯文本输出、颜色、配置覆盖、密钥混淆写回与请求头明文、`-nt/--no-tools`、禁止工具的异常调用与旧工具历史警告、上下文修复。
- **`tests/integration.rs`**：仅在 `GISH_INTEGRATION=1` 时运行；测试 harness 把 `DEEPSEEK_API_KEY` 写入临时 `gish.toml`（gish 本身不读环境变量），走通 `--init` → 输入 → 工具调用闭环并检查 JSON 输出与 JSONL。

测试通过不代表平台全覆盖：Linux/macOS 路径已实现但本仓库测试环境为 Windows。
