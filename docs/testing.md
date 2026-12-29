# 测试与检查

## 单元测试（不依赖网络）

```bash
cargo test
```

覆盖范围（详见 [SPEC.md](./SPEC.md) §13.1）：

- `shell.rs`：shell 解析（自动探测唯一绝对路径、按名称/路径解析、缺失/不支持 shell 报错）、模型描述文本、长输出中间截断与完整文件保存、超时杀进程（Unix 额外验证孙进程被杀）、非零退出码、无输出、stderr 大输出合并截断、命令不存在、`timeout_s` 越界不执行、UTF-8 输出、PowerShell 5.1 解析错误可读。
- `context.rs`：`reasoning_content` / `tool_calls` / `tool_call_id` 往返、首行 system 约束、非首行 system 忽略并警告、坏行跳过、追加行数、system 哈希检测、`--init` 不覆盖。
- `provider/openai_compat.rs`：文本响应、工具调用响应、并行 tool_calls 全部解析但只取首个、非法 arguments 降级、DeepSeek 顶层缓存字段与 OpenAI 嵌套缓存字段、请求体形状（不带 `temperature`/`thinking` 等）。
- `config.rs`：`[provider]`/`[gish]` 分表解析与逐级覆盖、`gish.toml` 向上查找在 git root 停止、`--config` 显式文件替代默认查找、`api_key` 解析（空串视为未配置）、`verbose`/`max_tokens`/`shell` 解析、`--init` 配置模板含探测到的 shell 路径且不覆盖、shell 写回（替换/插入/追加 `[gish]`、保留注释、路径转义）、缺失文件静默、显式文件缺失报错、非法 key/值/未分表报错。
- `tests/cli.rs`：`--version`/`-V`、`-h`/`--help`、`--init` 默认生成 `gish.jsonl` + 模板（`[gish]` 显式默认值、`[provider]` 注释含 `# api_key`）与非覆盖、已有配置保留、`-f` 自定义模板路径、自定义 `-c`、缺失 context、无输入退出 0（不要求配置）、多输入来源拒绝、配置缺 `api_key` 退出 2 且不改文件、环境变量 key 被忽略、非法配置退出 2、`-f` 显式配置替代项目配置查找、显式配置缺失退出 2、待处理 user 但缺 key 退出 2、坏配对自动修复。
- `tests/mock_e2e.rs`：本地 mock HTTP 服务器（无网络、0 token）验证 `--json`（顶层 schema、仅新增 messages、完整原始 responses、tool_results 内嵌未截断完整输出、`output_truncated` 与模型可见截断对照、HTTP 错误 JSON、MAX_TURNS JSON）、 配置 `max_turns=3` 时退出 3、默认无限轮（17 轮仍能完成）、多 tool_calls 仅执行首个、非法 arguments 与 `timeout_s=0` 回注、HTTP 400 退出 4、非法响应退出 1、`reasoning_content`/`tool_call_id` 回传、`reasoning_effort` 透传、缓存 usage 字段、运行中修改 system 的警告与下一轮重载、修复后上下文请求、`--input`/位置参数（文本与文件路径）/stdin/默认 `gish.jsonl`/`-f` 选择配置、配置中 `verbose`/`show_tool_calls`/`show_tool_results`/`max_turns` 与 `max_tokens` 生效，`max_turns=0`/省略为无限、自动探测 shell 路径写回且两次运行的 tools description 完全一致（含 `Current shell: <绝对路径> (...)`）、`-v` 合并 tokens/cache 与带单位时间的 `word=value` 输出和汇总、选项写在消息之后仍正确解析、`gish>` 工具调用块、顶格 `timeout=`/`exitcode=` 状态行与空行分隔、结果不加前缀及 2000 字符截断。

## 集成测试（门控，消耗 API 配额）

```bash
GISH_INTEGRATION=1 DEEPSEEK_API_KEY=... cargo test --test integration -- --nocapture
```

未设置 `GISH_INTEGRATION=1` 时测试直接返回。测试 harness 把环境变量 `DEEPSEEK_API_KEY`（仅测试注入用，gish 运行时不读取该环境变量）写入临时 `gish.toml`。覆盖：默认 `--init` 创建 `gish.jsonl` → 追加 user 消息“列出当前目录的 .rs 文件” → 不传 `-c` 运行 gish → 退出码 0、stdout 非空、JSONL 最后一条为 assistant 且保存了模型返回的 `reasoning_content`（若返回）。

## Lint 与类型检查

```bash
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```
