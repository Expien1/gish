# gish

单命令终端 agent harness：唯一持久状态是可编辑的纯文本 JSONL 上下文文件（默认 `gish.jsonl`），模型通过唯一工具 `shell` 观察或改变环境，最终文本打印到 stdout。

详细上手与日常用法见 [docs/guide.md](docs/guide.md)。需求文档：[docs/SPEC.md](docs/SPEC.md)。模块与数据流：[docs/architecture.md](docs/architecture.md)。

## 快速开始

```bash
cargo build --release

# 1. 初始化：生成 gish.jsonl + gish.toml 模板（均不覆盖已有文件）
gish --init
# 可选：用文件作为 system 提示词（未指定时使用内置默认提示词）
gish --init prompt.txt
# gish.toml 分为 [provider]（模型/端点/密钥）、[runtime]（shell、max_turns、obfuscate_api_key、enable_tools）、
# [output]（输出策略）、[repair]（上下文自动修复开关）；模板已显式填入 [runtime]/[output]/[repair] 默认值
# 与自动探测到的绝对 shell 路径；[provider] 字段默认注释，
# 手动取消注释并填入 api_key 即可（首次运行会按 [runtime] obfuscate_api_key=true 混淆写回）

# 2. 发起一次任务（--input / 位置参数 / 管道 stdin 三选一，默认读 gish.jsonl）
gish "列出当前目录的 .rs 文件"
# 或 gish --input "列出当前目录的 .rs 文件"
# 或 gish prompt.txt / gish --input prompt.txt（已存在文件路径读取全文）
# 或 echo "解释这个项目" | gish
```

`gish --input "hi"` 与 `gish "hi"` 等价；选项可写在消息前或后（消息以 `-` 开头时用 `--`）。常用简写：`-c/--context-jsonl`（默认 `gish.jsonl`）、`-f/--config`（指定 TOML 配置，替代默认 `gish.toml` 查找）、`-i/--init`（可加位置参数 `<file>` 自定义 system 提示词）、`-v/--version`、`-j/--json`。输出粒度由 `--show-tools off|call_only|all`、`--show-thinking`、`--show-metadata`（仅 JSON）控制；`--color auto|always|never` 控制终端着色（默认 auto；JSON stdout 永不着色）。`-nt/--no-tools` 关闭工具调用退化为纯文本聊天（请求不带 `tools`）；仅常用参数提供短选项（`-c/-f/-j/-i/-v/-h/-nt`），`--input`、`--show-*` 与 `--color` 无短选项。详见 [docs/json.md](docs/json.md) 与 [docs/guide.md](docs/guide.md)。

stdout 只输出用户选择的内容：默认是模型最终文本，可直接管道消费；`--show-tools`/`--show-thinking`/`--json` 按需扩展模型相关输出；所有警告、修复通知、错误写入 stderr。模型可多轮调用 `shell`（默认无限轮，可用 `[runtime] max_turns` 设正整数上限），每次 assistant 与 tool 消息都会追加回同一个 JSONL。

## 文档索引

| 文档 | 内容 |
|---|---|
| [docs/guide.md](docs/guide.md) | 详细使用指南：安装、输入、编辑上下文、配置、排错、多 agent 与递归用法 |
| [docs/cli.md](docs/cli.md) | 命令行参数与简写、输入来源、退出码 |
| [docs/config.md](docs/config.md) | 配置文件查找与层级、字段、`api_key`、`--config` |
| [docs/context.md](docs/context.md) | JSONL 格式、追加语义、自动修复及 `[repair]` 开关、system 哈希检查 |
| [docs/json.md](docs/json.md) | `-j/--json` 输出结构：messages 过滤规则、汇总 usage、模型可见工具结果、错误只写 stderr |
| [docs/design-notes.md](docs/design-notes.md) | 参考 FreeHand/pi/研究的设计来源、采用与未采用原因 |
| [docs/shell.md](docs/shell.md) | shell 工具契约、超时、截断、跨平台检测与 PowerShell UTF-8 兼容层 |
| [docs/architecture.md](docs/architecture.md) | 模块职责、依赖方向、agent 循环 |
| [docs/testing.md](docs/testing.md) | 单元/CLI/mock/集成测试与检查命令 |
| [docs/experiments.md](docs/experiments.md) | 上下文手工编辑、多 agent、递归 gish、system prompt 是否含工具描述的实测结论 |
| [docs/SPEC.md](docs/SPEC.md) | 权威需求与完成定义 |

## 构建与度量

- 依赖：直接运行时依赖 8 个（`ureq` 3.x `rustls`+`json`、`serde`、`serde_json`、`argh`、`anyhow`、`machine-uid`、`sha2`、`base64`），无禁止列表中的 crate。
- `cargo tree -e normal --prefix none | sed 's/ v[0-9].*//' | sort -u` 实测：**49** 个唯一 crate（含 `gish` 自身与 6 个 proc-macro/derive：`argh_derive`、`serde_derive`、`syn`、`proc-macro2`、`quote`、`unicode-ident`）；剥离 proc-macro 后为 **43** 个运行时 crate（新增的 `machine-uid` 在 Windows 上引入 `windows-registry` 等传递 crate）。
- `cargo tree` 实测说明：ureq 3.6.1 的 `rustls` feature 实际拉入 `aws-lc-rs`/`aws-lc-sys` 而非 `ring`，且 `rustls` + `webpki-roots` 本身带约 20 个传递 crate，因此 SPEC 中“传递依赖个位数 / 去重后 ≤ 10”的目标在当前允许依赖集合内无法达成；未引入任何禁止依赖，按允许列表实现并在此记录偏差。
- release 二进制（Windows x86_64 MSVC，`lto=true, strip=true, codegen-units=1`）：`ls -lh target/release/gish.exe` = **3.3M**（连同 `gish.pdb` 2.4M；Unix 平台请以当地 `ls -lh target/release/gish` 为准）。
- 测试：`cargo test` 全部通过（60 个单元测试 + 22 个 CLI 测试 + 21 个本地 mock 端到端测试；真实 API 集成测试默认门控跳过）。

## 真实运行示例

以下数据来自 Windows + PowerShell 5.1 上的一次实际 DeepSeek `deepseek-flash` 运行（CLI 名称按当前版本书写）：

```bash
$ gish --init
$ gish "列出当前目录的 .rs 文件，不要读取文件内容，最后用不超过20字中文总结"
```

stdout：

```text
当前目录下的 .rs 文件有 1 个：`demo.rs`

未读取该文件内容。

总结：仅一个rs文件
```

默认 stdout 只有最终回答（无 verbose/工具装饰）；启用工具/思考/JSON 时示例：

```bash
# 纯文本实时输出工具命令与模型可见结果，并包含思考
gish --show-tools all --show-thinking "列出当前目录的 .rs 文件"
# JSON：messages 为本次运行模型生成的 OpenAI 原生消息；usage 仅 --show-metadata 时出现
gish -j --show-tools all --show-thinking --show-metadata "列出当前目录的 .rs 文件"
```

JSONL diff 摘要（运行前 1 行，运行后共 7 行）：

```text
  1 system     （--init 模板，未改动）
+ 2 user       "列出当前目录的 .rs 文件，不要读取文件内容，最后用不超过20字中文总结"
+ 3 assistant  content=null, reasoning_content(145 字符), tool_calls=[shell: ls ... / find ...]
+ 4 tool       tool_call_id=call_..., exit_code= 0（PowerShell 语法错误信息为可读 UTF-8）
+ 5 assistant  content=null, reasoning_content(76 字符), tool_calls=[shell: Get-ChildItem ...]
+ 6 tool       tool_call_id=call_..., exit_code= 0, stdout="demo.rs\r\n"
+ 7 assistant  content="当前目录下只有 1 个 .rs 文件...", reasoning_content 由模型返回时已保存
```

同一上下文追加一轮（`"只回复：OK"`）时首请求 usage 为 `prompt_tokens=845`、`prompt_cache_hit_tokens=640`、`prompt_cache_miss_tokens=205`（命中率 75.7%），证明历史前缀（含 `reasoning_content`/`tool_calls`）被原样回传并命中缓存。

### 已执行的验证

- 实测 live（DeepSeek `deepseek-flash`）：位置参数、`--input`、管道 stdin、JSONL 末尾待处理 user 四种输入方式；多轮工具调用闭环且第二轮请求成功；`--config` 选择不同配置、`reasoning_effort` 透传；无效模型名返回 HTTP 400 -> 退出码 4 且 stderr 打印状态码与响应体前 500 字符。
- 本地 mock（0 token；仓库内 `tests/mock_e2e.rs` 16 个测试 + 独立脚本 33 项断言全部通过）：配置 `max_turns=3` -> 退出码 3、默认无限轮可完成 17+ 轮；多 `tool_calls` 仅执行首个并警告；非法 arguments 与 `timeout_s=0` 回注错误；HTTP 400 -> 4、非法 JSON -> 1；运行中修改 system 触发警告且下一轮重新加载可见；`reasoning_content`/`tool_call_id` 回传校验；DeepSeek 顶层与 OpenAI 嵌套缓存字段解析；请求体不含 `temperature`/`thinking`/默认 `reasoning_effort`；工具配对自动修复；API key 未写入任何 JSONL/输出产物。
- 实测缓存命中率（DeepSeek 自动前缀缓存）：同一任务多轮请求依次为 58.4%、74.1%、79.8%；续聊命中 640/845（75.7%）；多个独立会话相同 system 前缀也可命中（256 tokens）。

## 已知风险与边界

- 模型可通过 shell 修改 JSONL 中的 system 消息；gish 在运行结束时比较 system 哈希，仅在 stderr 警告，**不阻止、不还原**。用户风险自担，下一次运行前请检查警告。
- 轮数默认无限（`[runtime] max_turns = 0`），需要防失控时可配置正整数上限（达到退出码 3）；`DEFAULT_TIMEOUT_S = 600`、`MAX_TIMEOUT_S = 3600`、`OUTPUT_MAX_CHARS = 100_000` 仍为代码常量。
- v1 不支持并行工具调用：模型一次返回多个 `tool_calls` 时只执行第一个，其余忽略并在 stderr 警告。
- v1 不做流式输出：长响应用户看不到中间进度。
- 达到配置的 `max_turns` 上限时最后一条 tool result 已完整保存在 JSONL 中，不再重复追加摘要；摘要同时打印到 stderr。
- 手工编辑 JSONL 会破坏 `assistant.tool_calls` 与 `tool` 配对时，gish 在加载时自动删除缺失的另一半并原子写回文件（stderr 逐条警告），详见 [docs/context.md](docs/context.md#上下文自动修复删除优先)；未改动仍成对的行保持原文本。
- 多个 agent 可并行使用，但必须各自使用独立的上下文文件与工作目录；同一上下文文件并发运行没有文件锁，结果不保证（实测见 [docs/experiments.md](docs/experiments.md)）。
- agent 可以通过 shell 递归调用 gish 派发子 agent（实测两级递归成功）；子进程读取其工作目录向上找到的 `gish.toml`（或由命令显式 `-f` 指定配置），但 gish 没有递归深度限制或预算控制，递归会按层数放大 token 消耗。
- API key 保存在配置文件中：请把 `gish.toml` 加入 `.gitignore` 并限制文件权限；环境变量 `DEEPSEEK_API_KEY` 不再被读取。明文 `api_key` 首次运行后会混淆并写回为 `gish-enc:<salt>:<base64url>`（`[runtime] obfuscate_api_key = true` 时），绑定当前机器的 `machine_id`；换机/重装后无法解密，需要把明文 key 重新填进配置或设 `obfuscate_api_key = false`。这是防肩窥/误提交的混淆而非加密，同机可还原，详见 [docs/config.md](docs/config.md#api_key-混淆)。
- shell 自动探测的绝对路径会写回 `gish.toml` 的 `[runtime] shell`，之后不再探测；该路径同时写入 `shell` 工具 description（`Current shell: <path> (<type>).`），同一配置下请求前缀稳定，模型无需靠报错试错来识别 shell。
- 输出语义：stdout 只输出用户选择的内容（默认最终回答；`--show-thinking`/`--show-tools`/`--json` 按需扩展），stderr 只放警告/修复通知/错误；不再有 verbose/进度输出，纯文本不输出 metadata，JSON 的 `usage` 仅在 `--show-metadata` 时输出。
- Windows PowerShell 5.1 与 7+ 均按同一契约实现（`taskkill /T /F /PID` 杀进程树），本仓库在 Windows（Git Bash + PowerShell）上完成测试；Linux/macOS 路径（`$SHELL`、`process_group` + `kill -KILL -pgid`）已实现但未在本机实跑，需在对应平台执行 `cargo test` 验证。

## 许可证

本项目采用 [Apache License 2.0](LICENSE) 开源协议。
