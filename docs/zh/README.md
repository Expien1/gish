<p align="center">
  <img src="../img/gish.svg" alt="gish logo" width="120">
</p>

<h1 align="center">gish</h1>

<p align="center"><a href="../../README.md">English</a> | 简体中文</p>

gish 是一个遵循 Unix 哲学、可以接入管道的 LLM agent：它是一次性运行的命令行工具，读取一个 JSONL 对话文件，调用 OpenAI 兼容模型，允许模型执行 shell 命令，把结果追加回同一个文件，打印回答，然后退出。

把 LLM 看作一个文本过滤器——输入文本，输出文本——只是它恰好能执行 shell 命令。会话不藏在数据库或常驻进程里：它就是一个纯文本 JSONL 文件，每一行正是发给 API 的 `messages`。这意味着你可以手工编辑对话、做 diff、用 git 分支、从脚本灌入，或与任何其他命令行工具组合。交互式 TUI agent 很适合聊天——gish 自己也是用一个这样的工具（[pi](https://github.com/earendil-works/pi)）开发的——但它们很难脚本化。gish 探索的是设计空间的另一端：小巧、显式、一次性、易于自动化。

只有一个工具（`shell`）、一个持久文件、每轮一次请求。厂商差异是配置问题，而不是代码问题：任何 OpenAI Chat Completions 兼容端点，只要设置好 `[provider]` 字段即可使用；[`templates/providers/`](../../templates/providers/) 中还提供了 12 家厂商的现成片段。

## 快速开始

```sh
cargo install gish-agent      # 或从 GitHub Releases 下载二进制
gish --init "你的系统提示词"   # 创建 gish.jsonl 与 gish.toml
# 填写 [provider] 的 api_key / base_url / model，或从 templates/providers/ 复制片段
gish --print-request          # 查看实际请求；不联网、不写文件
gish "列出 src 中的 .rs 文件并统计行数"
gish -s "解释这个错误"         # 流式输出纯文本；加 --thinking-output 输出推理
echo "解释这个项目" | gish     # 通过 stdin 管道输入
gish -c other.jsonl "继续"     # 一个上下文文件 = 一个会话 / 一个 agent
```

一段简短的演示记录：

```text
$ gish -c demo.jsonl "how many .rs files are in src? run find if helpful" --tool-output call_only
$ find src -name '*.rs' | wc -l
      20
[exit: 0, 0.1s]
There are 20 Rust source files in src/.
$ gish -c demo.jsonl "which one defines the SSE parser?"
src/provider/sse.rs defines the SSE parser.
```

`gish --help` 会按用户意图分组打印全部选项（Conversation、Setup、Output、Preview、Info）。完整教程见 [guide.md](guide.md)；版本变更见 [CHANGELOG.md](../../CHANGELOG.md)。

## 亮点

- **一次性 CLI，而非守护进程。** 运行、取文本、退出。stdout 只承载你要的内容，诊断走 stderr，因此管道和 `$(...)` 都能直接使用。
- **会话就是一个可编辑的 JSONL 文件。** 每行一条消息，没有隐藏状态。像任何文本文件一样编辑、修复、diff、版本管理或删除。
- **只有一个工具：`shell`。** 模型可以读、写、执行命令，并自行搭建工作流。工具 schema 硬编码在程序里，修改上下文无法扩大它。
- **通过配置适配任意 OpenAI 兼容厂商。** 扁平的 `[provider]` 透传（`thinking`、`enable_thinking`、`reasoning_effort`、`max_tokens`、`temperature` 等）、额外 `headers`、`endpoint` 覆盖，以及 [`templates/providers/`](../../templates/providers/) 中带官方文档链接的 12 个厂商片段。
- **花 token 之前先预览。** `--print-request` 展示当前上下文的请求；`--dry-run` 模拟包含本次输入的首个请求。两者都不写文件、不访问网络。
- **流式纯文本输出。** `-s/--stream`（或 `--no-stream`）在 SSE 增量到达时即打印文本（配合 `--thinking-output` 也打印推理）；JSON 输出始终保持为单个对象。
- **无损保留厂商字段。** 消息或工具调用里的未知字段（例如豆包的 `encrypted_content`）会原样保留在 JSONL 中，并在后续轮次回放。
- **天生可组合。** 一个 agent 一个上下文文件；可与 git、shell 脚本、管道、cron 或其他 agent 组合。gish 可以递归调用 gish。
- **体量小。** 单二进制、同步 HTTP（`ureq`）、无异步运行时、依赖清单很短。

## 安装

- crates.io：`cargo install gish-agent`（包名 `gish-agent`，安装的二进制名为 `gish`）。
- GitHub Releases：下载 Linux x86_64、macOS x86_64/arm64 或 Windows x86_64 的压缩包，解压后把 `gish`（Windows 为 `gish.exe`）放到 `PATH`。
- 从源码：`cargo build --release` → `target/release/gish`（或 `target\release\gish.exe`）。

发布流程与打包见 [publishing.md](publishing.md)。

## 使用示例

### 配置与 API Key

配置位于 `gish.toml`（`gish --init` 生成模板：`[provider]` 的必要字段是生效的空值，其他表显式写出默认值）：

```toml
[provider]                    # 模型 / 端点 / 密钥——全部必填；无厂商默认值
api_key = "sk-..."            # 必填；首次运行混淆后可能变为 gish-enc:...
base_url = "https://api.deepseek.com"   # 未设置 endpoint 时必填
model = "deepseek-flash"      # 必填
# endpoint = "https://host/v1/chat/completions"   # 可选：完整 URL 覆盖（优先于 base_url）
# headers = { "X-Custom" = "value" }              # 可选：额外 HTTP 头
# [provider] 中的其他键都会原样透传进请求体，例如：
# thinking = { type = "enabled", clear_thinking = false }
# reasoning_effort = "high"
# max_tokens = 4096

[runtime]
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"  # 省略时自动探测
max_turns = 0                 # 0 = 无限（默认），正整数 = 硬上限
obfuscate_api_key = true      # 首次运行时混淆明文 api_key 并写回
enable_tools = true           # false = 纯文本聊天（无 shell 工具）

[output]
format = "text"               # text | json
metadata = false              # 仅 JSON：输出汇总 usage
tools = "off"                 # off | call_only | all
thinking = false              # 输出 reasoning_content
stream = false                # 流式输出纯文本（不能与 format = "json" 同用）
color = "auto"                # auto | always | never

[repair]                      # 上下文自动修复开关（默认均为 true）
invalid_lines = true          # 删除第 1 行之后的非法 JSON 行并写回
tool_pairing = true           # 删除未配对的 tool / tool_calls 消息并写回
```

- **CLI 覆盖：** 每个输出/工具开关都是三态的，可以在两个方向上覆盖配置：`--format <text|json>`、`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tool-output <off|call_only|all>`、`--tools`/`--no-tools`、`--color <mode>`；互相对立的组合（如 `--stream --no-stream`）是用法错误。
- **分层：** 内置默认值（只有 runtime/output/repair；`base_url`/`model` 没有厂商默认值）→ 用户配置（`$XDG_CONFIG_HOME/gish/config.toml` 或 `~/.config/gish/config.toml`）→ 最近的 `gish.toml`（向上查到 git 根目录）。每个键独立继承与覆盖；空字符串表示“未设置”，保留下层值；`false` 和 `max_turns = 0` 是真正的覆盖；`headers` 按名称合并，透传键则整体替换值（浅合并）；没有删除语法。`-f/--config <path>` 只使用内置默认值 + 该文件。
- **API Key：** 只从配置读取——没有环境变量，没有 `--api-key`，也从不写入 stdout/JSONL/日志。明文 key 会在首次运行时结合本机 machine id 和时间戳混淆，并写回提供它的文件；`gish --obfuscate-key` 可按需执行。这是混淆而非加密：换机器后需要重新输入明文 key。
- **默认值：** `gish --init` 会显式列出 `[runtime]`、`[output]`、`[repair]` 的默认值；`base_url`（除非设置了 `endpoint`）和 `model` 必填，缺失时会在任何请求之前以退出码 2 退出。
- 完整字段参考、解析器子集和写回规则：[config.md](config.md)。

### 任意 OpenAI 兼容厂商

厂商专属开关不在 gish 中做特判，它们就是普通的请求字段。写进 `[provider]`，gish 原样透传。可以从 [`templates/providers/`](../../templates/providers/) 的片段开始（12 家厂商：DeepSeek、通义千问（百炼）、Kimi、GLM、豆包（方舟）、MiniMax、硅基流动、千帆、混元（TokenHub）、星火、阶跃星辰、OpenAI——每个文件都链接官方文档并注明验证日期）。

```toml
# 智谱 GLM（open.bigmodel.cn）
[provider]
api_key = "sk-..."
base_url = "https://open.bigmodel.cn/api/paas/v4"
model = "glm-5.3"
# 可选，原样透传：
thinking = { type = "enabled", clear_thinking = false }
reasoning_effort = "high"
max_tokens = 4096
```

```toml
# 阿里云百炼 / 通义千问（兼容模式）
[provider]
api_key = "sk-..."
base_url = "https://dashscope.aliyuncs.com/compatible-mode/v1"
model = "qwen-plus"
enable_thinking = true
```

- `gish --print-request` 会展示实际将发送的内容，包括透传字段和打码后的 `Authorization` 头。
- gish 自己管理的键（`messages`、`tools`、`tool_choice`、`stream` 以及 `Authorization`/`Content-Type` 头）如果被写入，会被警告并忽略；`shell` 工具 schema 由 gish 持有。
- 需要 query string 的 base URL 会被保留：`https://host/v1?api-version=1` 变成 `https://host/v1/chat/completions?api-version=1`；也可以直接设置完整的 `endpoint`。
- 响应中可能包含 gish 不认识的字段（例如豆包的 `encrypted_content`）；它们会保留在 JSONL 中并在后续轮次回放。
- gish 以 DeepSeek 参考端点进行测试；切换厂商时，请查看各厂商模板中链接的官方文档，并用 `--print-request`/`--stream` 验证行为。

### 发送前先预览

两个预览命令都会向 stdout 打印 `POST <url>`、打码后的请求头、格式化 JSON 请求体，然后以 0 退出。二者都不发送请求。

```sh
gish --print-request                 # 当前上下文原样展示；首个/下一个请求；不修复、不写文件
gish --dry-run "hello"               # 模拟包含本次输入的首个请求；不写文件
```

- `--print-request` 展示当前上下文文件对应的请求，不接受输入，并以禁用修复的方式加载上下文（需要修复的上下文会报错）。在手工编辑 JSONL 或修改配置之后检查很方便。
- `--dry-run` 接受正常输入（`--input`/位置参数/stdin），只在内存中应用 `[repair]`（打印警告，文件不动），只在内存中把输入追加到预览的 `messages`，从不持久化 shell，也不混淆 key。没有输入且没有待处理 user 消息时，打印无待处理提示。
- 两者都允许未设置 `api_key`（`Authorization: Bearer <unset>`），并且都会在 `stream` 字段中体现 `[output] stream`。只展示首轮——后续轮次取决于模型回复。

### 上下文 JSONL 与自动修复

上下文是一个 JSONL 文件（默认 `gish.jsonl`）；每行是一条 [OpenAI](https://platform.openai.com/docs/api-reference/chat) 原生消息，整个文件就是对话历史。它可以手工编辑：只要第 1 行是合法的 `system` 消息，其余行是合法消息（或可被 `[repair]` 修复），它就能运行。继续对话就是在同一个文件上再次运行（带新输入，或手动追加一行 `role: "user"`）。

```json
{"role":"system","content":"You are gish, a terminal assistant. ..."}
{"role":"user","content":"list .rs files"}
{"role":"assistant","content":null,"reasoning_content":"...","tool_calls":[{"id":"call_1","type":"function","function":{"name":"shell","arguments":"{\"command\":\"ls *.rs\"}"}}]}
{"role":"tool","tool_call_id":"call_1","content":"demo.rs\n[exit: 0, 0.2s]"}
{"role":"assistant","content":"There is one demo.rs in the current directory.","reasoning_content":"..."}
```

- 第 1 行必须是 `system`；其他位置的 `system` 行会被警告并忽略；空行忽略。
- `reasoning_content` 必须原样保存和回放（带工具的思考模型有此要求）；消息、工具调用和函数上的未知厂商字段也会保留并回放。
- 自动修复（`[repair]`，默认两项都开）：第 1 行之后的非法 JSON 行、孤儿 `tool` 消息、未配对的 `tool_call` 会被删除、原子写回，并在 stderr 逐条报告。对应开关关闭时，gish 会带行号报错，并且不修改文件。
- 如果模型在运行期间通过 shell 修改了第 1 行，gish 会在结束时于 stderr 警告；它从不阻止或还原。格式细节与修复规则见 [context.md](context.md)。

### Shell 工具

模型唯一的工具是 `shell`；其 schema 硬编码在二进制中，从不存储于上下文文件：

```toml
[runtime]
# 省略时自动探测；Windows 上也可以用 Git Bash 的 sh.exe
shell = "C:\\Program Files\\Git\\bin\\sh.exe"
```

- 每次调用都在全新进程中运行：工作目录继承 gish 的 cwd（`cd` 不会持久化），环境变量继承，stdin 指向空设备；stdout 与 stderr 合并为一条流。
- `timeout_s`（1–3600 秒，默认 600）超时会杀死整棵进程树（Unix 进程组；Windows `taskkill /T /F`）；非零退出码对模型来说是正常结果，交由它解释。
- 输出超过 100,000 字符时截断中间部分；完整输出保存到临时文件，其路径附在结果末尾。
- 自动探测：Unix `$SHELL` → `bash`；Windows `pwsh` → `powershell` → 系统 PowerShell；绝对路径会写回配置（当存在配置文件时），工具描述会告诉模型 `Current shell: <path> (<type>).`。
- 禁用工具时（`-nt/--no-tools` 或 `enable_tools = false`），请求会省略 `tools`；返回的 `tool_calls` 会被警告并忽略，回复按纯文本处理。`--tools` 可在单次运行中覆盖配置里的 `enable_tools = false`。完整契约见 [shell.md](shell.md)。

### 输出：纯文本、流式、JSON、颜色

```sh
gish --thinking-output "任务"               # 包含推理（暗色）
gish --tool-output call_only "任务"         # 显示工具命令（青色）
gish --tool-output all "任务"               # 另外显示模型可见的工具结果（暗灰）
gish -s --thinking-output "任务"            # 增量到达时即流式输出
gish --format json --metadata-output "任务" # 结束时输出单个 JSON 对象，含汇总 usage
gish --format json --metadata-output "任务" | jq .usage  # 提取 usage（jq：https://jqlang.org/）
```

- **stdout / stderr：** stdout 只承载请求的输出；错误、警告、提示和修复消息都走 stderr（即便在 JSON 模式下）。
- **流式（`-s/--stream` 或 `[output] stream = true`）：** 仅限纯文本输出；与 JSON 输出冲突（`--format json`）。文本增量到达即打印；配合 `--thinking-output` 时，推理先以暗色打印，内容开始前重置样式。`--no-stream` 在单次运行中关闭配置的流式。工具调用参数会缓冲到流结束。如果厂商忽略 `stream` 而返回 JSON，gish 回退为普通非流式回复。流被中断时退出 1，且从不追加不完整的 assistant 消息。
- **JSON 模式（`--format json` 或 `[output] format = "json"`）：** 结束时打印一个 JSON 对象 `{"messages":[...],"usage":{...}?}`；`messages` 只包含本次运行中模型生成的消息，并受 `tools`/`thinking` 过滤；`--metadata-output` 增加汇总 `usage`（仅 JSON 输出）。JSON 永不着色，也从不流式输出。
- **颜色：** `auto` 探测 TTY/`NO_COLOR`/`TERM=dumb`；`always`/`never` 强制覆盖。最终答案用默认色；推理暗色；工具结果暗灰（比暗色更深，以便与推理区分）；工具命令青色；警告黄色；错误红色；提示暗色；JSON stdout 永不着色。
- **退出码：** 0 成功（包括 `--init`、`--version`、`--obfuscate-key`、预览、无待处理输入），1 运行时错误，2 配置/用法错误，3 达到正整数 `max_turns`，4 厂商返回非 2xx HTTP。用法错误会打印错误行加一条暗色提示 `Try 'gish --help' for usage.`；完整帮助只在 `-h/--help` 时打印。
- 细节见 [cli.md](cli.md) 与 [json.md](json.md)。

### 实用组合

**自然语言转 shell。** 由于输入输出都是文本，即使不用 shell 工具，模型也能输出命令：

> [!WARNING]
> 这会把模型输出直接灌进 shell，没有确认也没有沙箱。模型幻觉或提示注入可能执行危险命令。只在你信任模型输出时使用；也可以先去掉 `| sh`，人工检查输出。

```sh
gish --init "只输出 Bash 命令，不要解释或代码块"
gish -nt "统计本项目 .rs 代码行数（不含注释）" | sh
```

包进 shell 函数，你就有了一个自然语言 shell：

```sh
ask() { gish -c "$HOME/.cache/gish/ask.jsonl" "$*"; }   # 一个可复用的小助手
```

**用 git 给对话分支。** 一个上下文文件就是一个分支；`git checkout` 切换模型记忆：

```sh
gish -c plan.jsonl "设计功能 X"
cp plan.jsonl plan-b.jsonl && gish -c plan-b.jsonl "试试更简单的设计"
git add plan*.jsonl && git commit -m "snapshot agent contexts"
```

**两个 agent 互相评审。** 把一个 agent 的输出管道给另一个有独立上下文文件的 agent：

```sh
draft=$(gish -c writer.jsonl "为最新提交起草发布说明")
gish -c reviewer.jsonl "评审这份草稿并列出具体问题：$draft"
```

**子 agent。** 模型可以通过 shell 工具调用 gish 来分派子任务。给每个子 agent 独立的上下文文件和工作目录：

```sh
gish -c main.jsonl "用 gish -c research.jsonl 做调研，然后总结发现"
```

**配合普通 Unix 工具的用法。** 把 git diff 喂给提交信息生成器，或者用 cron 总结目录：

```sh
git diff --cached | gish -c commitmsg.jsonl "写一条 conventional commit 信息"
gish -c daily.jsonl "总结这个仓库今天修改的文件：$(git log --since=midnight --name-only --pretty=format: | sort -u)"
```

**可追溯的流式日志。** 把推理和回答保存在同一个流式文件中，同时照常打印：

```sh
gish -s --thinking-output "解释这段栈追踪：$(cat error.log)" | tee run.log
```

**调试请求。** 在怪罪模型之前，先检查实际发送了什么：

```sh
gish --print-request -c ctx.jsonl
gish --dry-run "透传字段对吗？" --color never
```

## 工作原理

核心流程是：gish 解析配置与输入，向 OpenAI 兼容端点发送 Chat Completions 请求（非流式或 SSE 流式），在模型要求时让它调用唯一的 `shell` 工具，把每条消息追加到 JSONL 文件，打印请求的输出。请求构造（`build_request_body` + `prepare`）是纯函数，由真实发送路径和两个预览命令共用，因此 `--print-request`/`--dry-run` 不会与实际发送内容产生偏差。

细节见 [architecture.md](architecture.md)、[context.md](context.md) 与 [SPEC.md](SPEC.md)。git 历史与 [CHANGELOG.md](../../CHANGELOG.md) 记录变更；大部分代码和文档是在需求文档基础上与 AI 对话完成的，并有人类设计输入与评审。

## 已知边界与注意事项

- 模型可以运行任意 shell 命令，包括修改上下文文件的 `system` 消息；system 哈希检查只在运行结束时于 stderr 警告。没有沙箱、审批流或递归限制。
- 完整上下文历史会发送给所配置的 API；不要在其中放置敏感数据。`gish.toml` 包含你的 key——不要提交到 git，并限制文件权限。
- `api_key` 混淆不是加密：同一台机器上可以还原，换机器或重装后需要重新输入明文 key。
- 只支持 OpenAI Chat Completions 线上格式（不支持 Anthropic Messages / Gemini 原生 / Responses API）。厂商差异通过配置透传与请求头处理；只测试了 DeepSeek——其他厂商请对照其文档和 `templates/providers/` 验证。
- 流式仅限纯文本，JSON 永不流式；没有并行工具调用（只执行第一个 `tool_calls`）、没有自动上下文压缩、没有会话数据库、没有 TUI。
- Ctrl+C 没有自定义处理：进程按操作系统信号退出；在 Unix 上正在运行的 shell 命令会在自己的进程组里继续运行；中断的流可能在 stdout 留下部分文本（但绝不会留下不完整的上下文消息）。完整清单见 [limitations.md](limitations.md)。

## 文档索引

| 文档 | 内容 |
|---|---|
| [guide.md](guide.md) | 完整教程：所有选项、预览模式、配置/上下文/shell、输出、多 agent |
| [cli.md](cli.md) | CLI 选项、冲突、输入、颜色、退出码、错误消息 |
| [config.md](config.md) | 配置来源/分层、四张表、透传/headers/endpoint、模板、`api_key` 混淆 |
| [context.md](context.md) | 上下文 JSONL 格式、修复规则、system 哈希 |
| [shell.md](shell.md) | shell 工具契约、超时、截断、shell 解析、PowerShell 5.1 兼容层 |
| [json.md](json.md) | JSON 输出结构、过滤规则、汇总 usage |
| [architecture.md](architecture.md) | 模块职责、依赖方向、数据流 |
| [limitations.md](limitations.md) | 中断、安全、功能边界、平台注意事项 |
| [testing.md](testing.md) | 测试分层、覆盖范围、检查命令 |
| [design-notes.md](design-notes.md) | 设计参考与取舍理由 |
| [publishing.md](publishing.md) | crates.io / GitHub Releases 发布与 CI 指南 |
| [SPEC.md](SPEC.md) | 需求与设计约束 |
| [CHANGELOG.md](../../CHANGELOG.md) | 最新版本说明（旧说明见 git 历史与 Releases） |
| [templates/providers/](../../templates/providers/) | 可直接复制的厂商片段，附官方文档链接 |

## 问答

### 为什么叫 gish？

它取自 “Ghost In the SHell” 开头的几个字母。我刚看完《攻壳机动队（2026 版）》，觉得这个名字很贴合 LLM 的现状：LLM 就像一个没有身体的灵魂，而 shell 是它的身体，让它能够控制一台计算机。

### 为什么只有一个工具（`shell`）？

一个 shell 工具就能读、写、运行，并自行搭建工作流；增加更多内置工具，大多只是增加 prompt 表面、token 成本，以及模型需要恢复的失败。如果任务需要可复用的工具，就在仓库里写个脚本，让模型去调用。

### 为什么用纯文本 JSONL 文件，而不用数据库或隐藏会话？

因为显式优于隐式。一个能打开、编辑、diff、删除的文本文件，比不透明的存储更容易调试和组合。把文件搬到另一台机器就是 `scp`；给对话分支就是用 `git`；清理坏掉的一轮就用你的编辑器（自动修复只是针对明确损坏的安全网）。

### 为什么不做 TUI 或常驻守护进程？

TUI 适合交互聊天，但很难脚本化。gish 是一条命令：它能融入管道、cron、git hook、shell 函数和其他 agent。如果你想要 TUI 或守护进程，可以包装 gish 或者 fork 它。

### 会支持 Anthropic Messages / Gemini 原生 / Responses API 吗？

不会原生支持。gish 只讲 OpenAI Chat Completions 形状的线上格式，厂商差异通过 `[provider]` 透传、headers 和 `endpoint` 处理。Anthropic 和 Gemini 都提供 OpenAI 兼容端点；如果你需要它们的原生协议，可以 fork gish 并添加 provider 适配器，或者在前面放一个网关。

### 为什么没有自动上下文压缩、记忆、成本预算或沙箱？

这些是有意为之的非目标：它们会给一个小巧的一次性工具引入隐藏状态和策略决策。请自己或写脚本裁剪 JSONL；用 JSON `usage` 计算成本；需要隔离就在容器或受限用户中运行 gish。按结果截断（shell 输出）让单条工具结果保持有界。

### 为什么没有并行工具调用或 JSON 流式输出？

只执行第一个 `tool_calls` 条目——这让循环保持确定，JSONL 保持线性。JSON 输出必须是一个完整对象，因此流式只用于纯文本。

### 以后会不断加新功能吗？

只有在想到或借鉴到更好的设计，或者需要重大修复时才会。 “如无必要，勿增实体”——你可以 fork 仓库添加你想要的东西，但用 shell 或其他 CLI 工具组合通常比把 gish 做得臃肿更好。

### 这个项目是怎么开发的？

灵感：在接触到 [pi](https://github.com/earendil-works/pi) 之后，我觉得极简 harness 是个很棒的主意——既省 token，又给模型留出思考空间。一开始我不相信单一 shell 工具就够用，还考虑过只给模型一个 Python 解释器、依靠 Python 生态。后来我意识到，用 Python 搭建任务所需的所有工具，本质上就是让模型创造自己的技能——而技能会不断增长，模型在造完工具后常常忘了原本的任务。我的结论是：任务中途造工具会污染模型的上下文并降低表现。

后来 [FreeHand](https://github.com/microsoft/FreeHand) 的出现表明，如今的 agent 仅凭一个 bash 工具也能做得很好。gish 大量借鉴了 [FreeHand](https://github.com/microsoft/FreeHand) 和 [pi](https://github.com/earendil-works/pi)；设计细节见 [design-notes.md](design-notes.md)。

实现：我主要贡献想法、设计和评审；大部分代码和文档是用 [DeepSeek](https://www.deepseek.com/) + [pi](https://github.com/earendil-works/pi) 写的。今后我会尝试引导 AI 用 gish 做更多实验，探索 LLM 的边界与能力。

## 致谢

感谢所有相关的开源项目、模型和研究，也感谢每一位无私分享的人。希望这个项目能帮到你，或者带来一些启发。
