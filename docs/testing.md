# 测试与检查

## 单元测试（不依赖网络）

```bash
cargo test
```

覆盖范围（详见 [SPEC.md](./SPEC.md) §13.1）：

- `shell.rs`：长输出中间截断与完整文件保存、超时杀进程（Unix 额外验证孙进程被杀）、非零退出码、无输出、stderr 大输出合并截断、命令不存在、`timeout_s` 越界不执行。
- `context.rs`：`reasoning_content` / `tool_calls` / `tool_call_id` 往返、首行 system 约束、非首行 system 忽略并警告、坏行跳过、追加行数、system 哈希检测、`--init` 不覆盖。
- `provider/openai_compat.rs`：文本响应、工具调用响应、并行 tool_calls 全部解析但只取首个、非法 arguments 降级、DeepSeek 顶层缓存字段与 OpenAI 嵌套缓存字段、请求体形状（不带 `temperature`/`thinking` 等）。
- `config.rs`：逐级覆盖顺序、缺失文件静默、非法 key/值报错、项目配置向上查找在 git root 停止。
- `tests/cli.rs`：`--version`、`--init` 与非覆盖、缺失 context、无输入退出 0、多输入来源拒绝、缺 API key 退出 2 且不改文件、非法配置退出 2、待处理 user 但缺 key 退出 2。
- `tests/mock_e2e.rs`：本地 mock HTTP 服务器（无网络、0 token）验证 `MAX_TURNS=16` 退出 3、多 tool_calls 仅执行首个、非法 arguments 与 `timeout_s=0` 回注、HTTP 400 退出 4、非法响应退出 1、`reasoning_content`/`tool_call_id` 回传、`reasoning_effort` 透传、缓存 usage 字段、运行中修改 system 的警告与下一轮重载。

## 集成测试（门控，消耗 API 配额）

```bash
GISH_INTEGRATION=1 DEEPSEEK_API_KEY=... cargo test --test integration -- --nocapture
```

未设置 `GISH_INTEGRATION=1` 时测试直接返回。覆盖：`--init` → 追加 user 消息“列出当前目录的 .rs 文件” → 运行 gish → 退出码 0、stdout 非空、JSONL 最后一条为 assistant 且保存了模型返回的 `reasoning_content`（若返回）。

## Lint 与类型检查

```bash
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```
