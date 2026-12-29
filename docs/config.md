# 配置

需求依据见 [SPEC.md](./SPEC.md) §6。配置分为两个表：`[provider]` 放模型/端点/密钥，`[gish]` 放 gish 自身运行设置。

## 配置文件来源

1. 给出 `--config <path>`（`-f`）时：使用**内置默认值 + 该文件**；不再读取默认 `gish.toml` 或用户级配置。文件必须存在且合法。
2. 未给出 `--config` 时，从低到高叠加：
   - 内置默认值：`base_url = "https://api.deepseek.com"`，`model = "deepseek-flash"`
   - 用户级 `$XDG_CONFIG_HOME/gish/config.toml`，否则 `~/.config/gish/config.toml`（Windows 回退 `%USERPROFILE%\.config\gish\config.toml`）
   - 项目级 `gish.toml`：从 cwd 向上查找，遇到包含 `.git` 的目录（检查该目录后停止）或文件系统根为止

逐级覆盖：上层出现的字段覆盖下层，未出现的字段继承下层；缺失的配置文件静默忽略，语法错误或非法值以退出码 2 报错。旧文件名 `.gish.toml` 不再被识别。

## 字段

```toml
# 模型/端点设置（OpenAI 兼容）
[provider]
api_key = "sk-..."            # 实际运行 agent 时必填；空串/缺失 -> gish: api_key not set in config
base_url = "https://api.deepseek.com"
model = "deepseek-flash"
reasoning_effort = "high"     # 可选：minimal|low|medium|high|xhigh|max|ultra
max_tokens = 4096             # 可选：单次回复 completion token 上限，正整数；不填不传

# gish 自身运行设置
[gish]
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"  # 可选：shell 可执行文件路径或名称；空/不填自动探测
verbose = false               # 可选：true 时打印每轮用量与汇总（等效 -v）
show_tool_calls = false       # 可选：true 时打印模型工具调用（等效 --show-tool-calls）
show_tool_results = false     # 可选：true 时打印工具返回（等效 --show-tool-results）
max_turns = 0                 # 可选：每次运行的最大模型请求轮数；0 = 无上限（默认），正整数 = 硬上限
```

- `api_key`：仅从配置文件读取，**不使用环境变量**；不会写入 stdout、JSONL 或日志。
- `max_tokens`：可选；限制单轮输出成本，不填则请求体不携带该字段。
- `verbose` / `show_tool_calls` / `show_tool_results`：可选；命令行对应开关与配置为逻辑或；输出格式与设计意图见 [guide.md](guide.md#8-用量缓存与过程观察)。
- `max_turns`：可选；默认 `0` 表示**无限轮**；设为正整数时限制单次运行的模型请求轮数（每轮一次 `/chat/completions`，含最终回答轮）。达到上限且未得到纯文本回答时退出码 3、JSON 错误 `type=max_turns`，已完成的消息与工具结果保留。是否设置由用户决定：gish 默认不设人为小上限。
- `shell`：可写绝对/相对路径（推荐）或 PATH 中的名称（如 `bash`）。支持 `bash`/`zsh`/`sh`/`dash`/`ksh`/`fish`/`ash`（`-c`）、`pwsh`（`-Command`）、`powershell.exe`（PowerShell 5.1 UTF-8 兼容层）、`cmd.exe`（`/D /C`）；未知 shell 在启动前以退出码 2 报错。
- 解析器支持 `[provider]` / `[gish]` 表、`#` 注释、引号字符串（`\"` `\\` `\n` `\t` 转义）、`true|false`、正整数；未在表内的键、未知表、未知 key 均报错。
- 配置文件包含密钥：建议将 `gish.toml` 加入 `.gitignore`，不要把真实 key 提交到版本库。
- `gish --init` 在缺失时生成 `gish.toml` 模板：`[gish]` 显式填好 gish 的全部默认值（探测到的绝对 shell 路径、`verbose=false`、`show_tool_calls=false`、`show_tool_results=false`），`[provider]` 字段默认全部注释掉（含 `# api_key`，需要用户自行取消注释并填写）。已有配置文件不会被覆盖；若 `--init` 给了 `-f <path>`，模板写到该路径。

## 自动探测 shell 并写回

- 运行 agent 时若 `[gish] shell` 为空：按平台自动探测绝对路径（Windows：`pwsh` → `powershell.exe` → 系统目录 PowerShell；Unix：`$SHELL` → PATH 中的 `bash`）。
- 解析结果（**实际可执行文件的绝对路径**）会自动写回当前生效的配置文件（`--config` 指定文件，否则最近的项目 `gish.toml`，否则已存在的用户配置），并把 `shell = "bash"` 这类名称/相对路径规范化为绝对路径。写回保留文件其他行、注释与格式；文件不可写时只在 stderr 警告并继续运行。
- 效果：首次运行后配置文件固定了 shell 路径，后续运行**不再探测**，`shell` 工具的 description（包含 `Current shell: <绝对路径> (<类型>).`）保持完全一致，不破坏提示前缀缓存。
- 写回失败（只读文件）时每次运行仍会探测，但同一环境下结果一致；建议保证配置文件可写。

## 设计意图

- **为什么分 `[provider]` / `[gish]`**：模型/端点/密钥属于 provider 适配层，`shell`/输出展示属于 gish 运行层；分表后配置可读、可整表迁移（换模型只改 `[provider]` 或换文件），也避免新增 provider 字段时与运行参数混淆。
- **为什么 `[gish]` 写死默认值、`[provider]` 注释掉**：`[gish]` 字段是 gish 自身行为，--init 显式写出全部默认值便于用户发现与修改；`[provider]` 字段是厂商/协议侧设置，gish 只提供内置回退（省略仍可运行），注释形式明确表示“这不是 gish 的运行默认值”，需要时再取消注释。
- **为什么不提供 `--api-key`**：命令行参数会留在 shell 历史与进程列表中；`--init` 只生成模板，`api_key` 以注释占位提示用户手动填写（或由外部工具安全注入），避免参数泄露。
- **为什么自动写回 shell 路径**：首次解析后固定绝对路径，避免每次探测导致工具 description 变化，同时保持工具 description 稳定以命中前缀缓存（详见下文与 [shell.md](shell.md)）。
- **为什么默认无限轮 + 可选 `max_turns`**：固定的小上限会截断复杂任务；参考 FreeHand（headless 默认 1000、交互默认无限）与 pi（coding-agent 无固定默认上限，durable 层可选 `maxTurns`），gish 默认不限制，仅保留可选正整数上限用于无人值守保护。参考细节见 [design-notes.md](design-notes.md)。
- **为什么诊断统一 `word=value` 且写 stderr**：stdout 只保留模型最终文本以便管道消费；合并相关数字（`tokens=输入/输出`、`cache=命中/总数(比例)`）、时间带 `s` 单位，减少噪音且可 grep；`verbose`、工具调用、工具结果三项独立开关、互不重复；工具调用用 `gish>` 块、状态行（`timeout=`/`exitcode=`）顶格并上下空行分隔（详见 [guide.md](guide.md#8-用量缓存与过程观察)）。

## 模型相关配置：为什么加这些、为什么不加那些

已支持：

| 字段 | 类别 | 为什么值得配置 |
|---|---|---|
| `provider.base_url` | 模型 | 切换兼容端点/代理/本地网关，不重新编译二进制 |
| `provider.model` | 模型 | 不同任务用不同模型；准备多份配置文件用 `--config` 切换 |
| `provider.api_key` | 模型 | 密钥随配置走，不同配置可用不同账号/额度 |
| `provider.reasoning_effort` | 模型 | DeepSeek 思考模式的实际推理强度，影响质量/延迟/token 成本；留空用厂商默认 |
| `provider.max_tokens` | 模型 | 限制单次输出 token，防止跑偏时成本失控；过小会截断答案 |
| `gish.verbose` | gish | 观察 usage 与缓存命中率；配置后该项目默认开启 |
| `gish.shell` | gish | 指定/固定执行命令的 shell（如上文），同时决定工具 description 内容 |

暂不支持，以及原因：

- `temperature` / `top_p` / `presence_penalty` / `frequency_penalty`：DeepSeek 思考模式下这些参数不生效（设置不报错但被忽略），暴露出来会造成“调了参数但没效果”的误解。
- `thinking` / 思考开关：gish 使用 OpenAI Chat Completions 格式，该字段属于其它 API 形状；v1 明确不传。
- `tools` / `tool_choice` / 并行工具调用 `n`：工具 schema 硬编码是安全边界（模型不能通过改上下文扩大能力），v1 也明确不支持并行工具调用。
- `stream`：v1 不做流式，配置无意义。
- `stop`、`user`、`response_format` 等：当前 agent 场景收益低，且增加行为差异与复杂度。
- 运行期常量（`DEFAULT_TIMEOUT_S`、`MAX_TIMEOUT_S`、`OUTPUT_MAX_CHARS`）：目前仍是代码常量以保证行为可预测；轮数上限已作为 `[gish] max_turns` 开放，默认无限。

> 说明：这些字段并非所有 OpenAI 兼容厂商通用。`api_key`/`base_url`/`model`/`max_tokens` 较常见但有差异（Azure 认证头与路径、OpenAI 新模型改用 `max_completion_tokens`、Anthropic 原生协议不同等）；`reasoning_effort` 通用性最低。详见 [guide.md](guide.md) 的「模型字段的通用性」一节。
