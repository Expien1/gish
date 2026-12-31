# gish

单命令终端 agent harness：唯一持久状态是可编辑的纯文本 JSONL 上下文文件（默认 `gish.jsonl`），模型通过唯一工具 `shell` 观察或改变环境，最终文本打印到 stdout。

上手用法见 [docs/guide.md](docs/guide.md)，需求见 [docs/SPEC.md](docs/SPEC.md)，模块结构见 [docs/architecture.md](docs/architecture.md)。

## 快速开始

```bash
cargo build --release

# 1. 初始化：生成 gish.jsonl + gish.toml 模板（均不覆盖已有文件）
gish --init
gish --init prompt.txt      # 可选：system 提示词取自文件/字面文本/stdin

# 2. 发起任务（--input / 位置参数 / 管道 stdin 三选一，默认读 gish.jsonl）
gish "列出当前目录的 .rs 文件"
gish --input "列出当前目录的 .rs 文件"   # 与上一行等价
gish prompt.txt                          # 参数是已存在文件路径时读取全文
echo "解释这个项目" | gish
```

`gish.toml` 分 `[provider]`（模型/端点/密钥）、`[runtime]`（shell、`max_turns`、`obfuscate_api_key`、`enable_tools`）、`[output]`（输出策略）、`[repair]`（上下文自动修复开关）；模板显式填默认值，`[provider]` 默认注释，手动填入 `api_key` 即可（明文首次运行默认混淆写回）。

常用参数：`-c` 上下文路径、`-f` 配置文件、`-i` 初始化、`-j` JSON 输出、`-nt/--no-tools` 关闭工具（纯文本聊天）、`--obfuscate-key` 单独混淆配置中的 `api_key`、`-v` 版本、`-h` 帮助；输出粒度由 `--show-tools off|call_only|all`、`--show-thinking`、`--show-metadata`（仅 JSON）控制，`--color auto|always|never` 控制终端着色。完整参数见 [docs/cli.md](docs/cli.md)。

stdout 只输出用户选择的内容（默认最终文本，可直接接管道）；警告、修复通知、错误写入 stderr。模型可多轮调用 `shell`（默认无限轮，`[runtime] max_turns` 可设正整数上限），每轮的 assistant 与 tool 消息都追加回同一个 JSONL。

## 文档索引

| 文档 | 内容 |
|---|---|
| [docs/guide.md](docs/guide.md) | 使用指南：安装、配置、输入、编辑上下文、输出、排错、多 agent |
| [docs/cli.md](docs/cli.md) | 命令行参数、输入来源、退出码、错误信息 |
| [docs/config.md](docs/config.md) | 配置文件查找与层级、字段、模板、`api_key` 混淆 |
| [docs/context.md](docs/context.md) | JSONL 格式、追加语义、自动修复与 `[repair]`、system 哈希 |
| [docs/json.md](docs/json.md) | `-j/--json` 输出结构与过滤规则 |
| [docs/shell.md](docs/shell.md) | shell 工具契约、超时、截断、跨平台检测 |
| [docs/architecture.md](docs/architecture.md) | 模块职责、依赖方向、数据流 |
| [docs/testing.md](docs/testing.md) | 测试分层与检查命令 |
| [docs/design-notes.md](docs/design-notes.md) | 参考来源、采用与未采用的设计取舍 |
| [docs/experiments.md](docs/experiments.md) | 实测记录：编辑上下文、多 agent、递归、system prompt 对比 |
| [docs/SPEC.md](docs/SPEC.md) | 权威需求与完成定义 |

## 构建与度量

- 直接依赖 8 个：`ureq` 3.x（`rustls`+`json`）、`serde`、`serde_json`、`argh`、`anyhow`、`machine-uid`、`sha2`、`base64`；无禁止列表中的 crate。
- `cargo tree -e normal --prefix none | sed 's/ v[0-9].*//' | sort -u`：**49** 个唯一 crate（含 6 个 proc-macro/derive；剥离后 **43** 个运行时 crate）。ureq 的 `rustls` 实际拉入 `aws-lc-rs` 及约 20 个传递 crate，故 SPEC 的“传递依赖 ≤ 10”目标无法在允许依赖集合内达成，已按允许列表实现并记录偏差。
- release 二进制（Windows x86_64 MSVC，`lto=true, strip=true, codegen-units=1`）：`target/release/gish.exe` **3.3M**（`gish.pdb` 2.4M；其他平台以本地 `ls -lh` 为准）。
- 测试：`cargo test` 全部通过（60 单元 + 26 CLI + 21 本地 mock；真实 API 集成测试默认门控跳过）。

## 真实运行示例

Windows + PowerShell 5.1、DeepSeek `deepseek-flash`：

```bash
$ gish --init
$ gish "列出当前目录的 .rs 文件，不要读取文件内容，最后用不超过20字中文总结"
当前目录下的 .rs 文件有 1 个：`demo.rs`

未读取该文件内容。

总结：仅一个rs文件
```

启用过程输出或 JSON：

```bash
gish --show-tools all --show-thinking "列出当前目录的 .rs 文件"
gish -j --show-tools all --show-thinking --show-metadata "列出当前目录的 .rs 文件"
```

JSONL 变化摘要（1 行 → 7 行）：`+ user`、`+ assistant`（`content=null`、带 `reasoning_content` 与 `tool_calls`）、`+ tool`（退出码 0）、`+ assistant`（再次调用 shell）、`+ tool`（`stdout="demo.rs\r\n"`）、`+ assistant`（最终文本 + `reasoning_content`）。同一上下文续聊首请求 usage `prompt_tokens=845`、`prompt_cache_hit_tokens=640`、`prompt_cache_miss_tokens=205`（历史前缀与 `reasoning_content`/`tool_calls` 原样回传并命中缓存）。

更多验证记录见 [docs/testing.md](docs/testing.md) 与 [docs/experiments.md](docs/experiments.md)。

## 已知风险与边界

- 模型可通过 shell 修改 JSONL 中的 system 消息；system 哈希检查仅在结束时 stderr 警告，不阻止、不还原。
- 默认无限轮（`[runtime] max_turns = 0`，正整数可设上限，达到退出码 3）；`DEFAULT_TIMEOUT_S = 600`、`MAX_TIMEOUT_S = 3600`、`OUTPUT_MAX_CHARS = 100_000` 为代码常量。
- 不支持并行工具调用（多个 `tool_calls` 只执行第一个并警告）；不做流式输出（无中间进度）。
- 手工编辑破坏 `assistant.tool_calls` 与 `tool` 配对、或出现非法 JSON 行时，默认自动删除并原子写回（stderr 逐条警告）；`[repair]` 可关闭改为报错退出 1，详见 [docs/context.md](docs/context.md#上下文自动修复删除优先)。
- 多个 agent 可并行，但须各自使用独立上下文与工作目录；同一上下文并发无文件锁。agent 可递归调用 gish 派发子 agent，但没有递归深度或预算限制。
- `gish.toml` 保存 API key：加入 `.gitignore` 并限制权限；不读取 `DEEPSEEK_API_KEY`。明文 `api_key` 首次运行默认混淆写回为 `gish-enc:...`（绑定本机 `machine_id`）；换机/重装后需重填明文或设 `obfuscate_api_key = false`。这是防肩窥/误提交的混淆，不是加密，同机可还原，详见 [docs/config.md](docs/config.md#api_key-混淆)。
- 自动探测的 shell 绝对路径写回 `[runtime] shell`，并写入工具 description 的 `Current shell: <path> (<type>).`，同一配置下前缀稳定。
- 输出语义：stdout 只输出用户选择的内容；stderr 只放警告/修复通知/错误；纯文本不输出 metadata，JSON 的 `usage` 仅在 `--show-metadata` 时输出。
- 本仓库在 Windows（Git Bash + PowerShell 5.1/7+）完成测试；Linux/macOS 路径已实现但未在本机实跑，需在对应平台执行 `cargo test`。

## 许可证

[Apache License 2.0](LICENSE)
