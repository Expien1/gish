<p align="center">
  <img src="docs/gish.svg" alt="gish logo" width="120">
</p>

<h1 align="center">gish</h1>

这是一次新的纯命令行 LLM 交互尝试：结合 Unix 哲学，打造一个更灵活、更简洁的命令行工具来调用 agents，而不只是用 TUI 模拟 GUI 的操作。TUI 也很好用（这个项目我也是用 [earendil-works/pi](https://github.com/earendil-works/pi) 开发的），但我认为世界上应该存在另一种纯命令行的交互方式。

将 LLM 看作一个黑箱，输入的是文本，输出的也是文本，这不就是一个文本流处理工具吗？那能不能做成一个类 Unix 的命令行工具呢？

所以 gish 不是常驻的聊天程序，而是一次性运行、输出后即退出的命令行工具。它直接用外部文件存储上下文，每个上下文文件相当于一个 session，每次运行都会记录到这个文件里；上下文本身就是 JSONL，因此可以直接按 JSONL 格式管理 agents 的上下文。

这个 JSONL 上下文文件逐行对应模型请求中的 `messages` 数组。我也尝试过把上下文简化成人类更易读的形式，但其实没有多少地方可以简化，所以不如把整个 `messages` 字段完整展示出来；对于需要管理上下文的人来说这会更清晰直观——显式优于隐式。

gish 其实并不是很像一个 harness，只有一个 shell 工具的调用，更像是一个 API 收发器，其他能力更多是交给外部调用 gish 的 shell 来实现。例如配合 [git](https://git-scm.com/) 管理上下文文件，就能实现多分支对话；发挥你的想象力和创造力，你完全可以用 shell 脚本和其他命令行工具来组合出你想要的 harness 功能。

更进一步，你甚至可以让 agents 自己使用 gish 来调度其他 agents，这也是我将 shell 作为唯一工具的原因。可以说 gish 天然适合多 agent 协作：每个上下文文件就代表一个 agent，管理这些上下文文件就是管理不同的 agents；它们的输出都是纯文本，这些文本如何流动就决定了 agents 之间如何沟通和协作——这就是遵循 Unix 哲学带来的灵活性，即使在 AI 时代也不过时。

## 核心功能总结

1. 用外部文件来管理上下文
2. 符合 Unix 哲学的可组合输出
3. 极简工具调用，只提供一个 shell
4. 实现简洁、小巧、易理解，保持最小依赖
5. 天然支持多 agents，一个上下文文件就对应一个 agent

## 安装

### 从 [crates.io](https://crates.io/) 安装

```sh
cargo install gish-agent
gish --version  # 测试是否安装成功
```

> [crates.io](https://crates.io/) 包名为 `gish-agent`，安装后的可执行文件名为 `gish`。

### 从 GitHub Releases 下载

每个版本提供 Linux x86_64、macOS x86_64/arm64、Windows x86_64 的压缩包；解压后把 `gish`（Windows 为 `gish.exe`）放入 `PATH`。

### 从源码构建

```sh
cargo build --release
# Linux/macOS: target/release/gish
# Windows:     target\release\gish.exe
```

发布流程与各平台打包见 [docs/publishing.md](docs/publishing.md)。

## 快速开始

```sh
gish --init "系统提示词"   # 创建 gish.jsonl 上下文与 gish.toml 配置模板（不覆盖已有文件）
# 编辑 gish.toml，取消注释并填入 [provider] api_key
gish "你好"                # 默认使用当前目录的 gish.jsonl，只输出最终回答
gish -c ctx.jsonl "继续"   # 指定已存在的上下文文件继续之前的对话
echo "解释这个项目" | gish # 通过管道输入
gish prompt.txt            # 读取文件内容作为提示词（文件不存在时按字面文本）
```

完整参数、冲突规则与退出码见 [docs/cli.md](docs/cli.md)；完整使用教程见 [docs/guide.md](docs/guide.md)。

## 使用示例

### 配置与 API Key

配置写在 `gish.toml`（`gish --init` 会生成带注释默认值的模板）：

```toml
[provider]                    # 模型/端点/密钥
api_key = "sk-..."            # 必填；也可等首次运行混淆后保留 gish-enc:...
base_url = "https://api.deepseek.com"
model = "deepseek-flash"      # 其他可选：deepseek-v4-pro
reasoning_effort = "high"     # 可选：minimal|low|medium|high|xhigh|max|ultra
max_tokens = 4096             # 可选

[runtime]                     # 执行环境
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"  # 不填自动探测
max_turns = 0                 # 0 = 无限（默认），正整数 = 硬上限
obfuscate_api_key = true      # 明文 api_key 首次运行自动混淆写回
enable_tools = true           # false = 纯文本聊天

[output]                      # 输出策略
format = "text"               # text | json
metadata = false              # 仅 JSON：输出汇总 usage
tools = "off"                 # off | call_only | all
thinking = false              # 输出 reasoning_content
color = "auto"                # auto | always | never

[repair]                      # 上下文自动修复开关（默认 true）
invalid_lines = true          # 删除首行后的非法 JSON 行并写回
tool_pairing = true           # 删除不配对的 tool / tool_calls 并写回
```

配置查找顺序：内置默认值 → 用户配置（`$XDG_CONFIG_HOME/gish/config.toml` 或 `~/.config/gish/config.toml`）→ 最近的项目 `gish.toml`（从 cwd 向上查找到 git 根）；字段逐级覆盖。`-f/--config <path>` 指定配置时只用内置默认值 + 该文件。

API Key 只能从配置读取（不读环境变量，不提供 `--api-key`，不写入 stdout/JSONL/日志）。

API Key 混淆功能：默认把明文 `api_key` 按本机 `machine_id` + 纳秒时间戳做混淆后写回提供该 key 的配置文件，只替换该行、保留其他内容；之后每次调用先解密再使用。

- **只是混淆，不是加密**，换机/重装系统后需重新填入明文；
- `obfuscate_api_key = false` 只关闭自动写回（不能解密已有密文）。
- 也可手动执行 `gish --obfuscate-key` 只做混淆并退出。

字段完整说明与设计意图见 [docs/config.md](docs/config.md)。

### 上下文 JSONL 与自动修复

上下文是单个 JSONL 文件（默认 `gish.jsonl`），每行一条 [OpenAI](https://platform.openai.com/docs/api-reference/chat) 原生消息，整个文件就是一次对话历史，也可以把它理解为 session；允许手动编辑，只要第一行是合法 `system`、其余行是合法消息（或可由 `[repair]` 自动修复），就能运行（未知 `role` 等语义问题由 API 决定是否接受）；继续对话就相当于用同一文件再运行一次（或追加一条 `role: "user"` 后运行 `gish`）。

```json
{"role":"system","content":"You are gish, a terminal assistant. ..."}
{"role":"user","content":"列出 .rs 文件"}
{"role":"assistant","content":null,"reasoning_content":"...","tool_calls":[{"id":"call_1","type":"function","function":{"name":"shell","arguments":"{\"command\":\"ls *.rs\"}"}}]}
{"role":"tool","tool_call_id":"call_1","content":"demo.rs\n[exit: 0, 0.2s]"}
{"role":"assistant","content":"当前目录有一个 demo.rs。","reasoning_content":"..."}
```

> 第一行必须是 `system`，其他位置的 `system` 会被忽略并警告；空行忽略。

自动修复功能：

- 可通过配置 `[repair]` 逐项开关，默认开启
- 开启时，自动删除首行后的非法 JSON 行、孤儿 `tool` 消息、缺失配对的 `tool_call`，写回并逐条警告
- 关闭对应项时，改为带行号报错，不修改文件

格式细节、修复规则与示例见 [docs/context.md](docs/context.md)。

### Shell 工具

模型的工具只有 `shell`，schema 硬编码在程序中，不进入上下文文件：

```toml
[runtime]
# 不填自动探测；Windows 下也可填 Git Bash 的 sh.exe
shell = "C:\\Program Files\\Git\\bin\\sh.exe"
```

- 每次调用独立进程：工作目录继承 gish 的 cwd（`cd` 不持久化）、环境变量继承、stdin 指向空设备；stdout 与 stderr 合并为一个输出流
- 超时杀死整棵进程树（Unix 进程组 / Windows `taskkill /T /F`）；非零退出码是正常结果，交给模型判断
- 自动探测：Unix `$SHELL`→`bash`，Windows `pwsh`→`powershell`→系统 PowerShell，并把绝对路径写回配置里（存在配置文件时）
- 工具 description 会附带 `Current shell: <绝对路径> (<类型>).`，让模型第一轮就知道该用哪种语法
- 关闭工具（`-nt/--no-tools` 或 `enable_tools = false`）后请求不携带 `tools`，模型没有可调用的工具；若仍返回 `tool_calls`，gish 会警告并忽略，按纯文本回复

完整契约、超时与 PowerShell 兼容层说明见 [docs/shell.md](docs/shell.md)。

### 输出与 JSON

```sh
gish --show-thinking "任务"                # 输出思考
gish --show-tools call_only "任务"         # 输出模型使用的命令
gish -j --show-metadata "任务"             # 获取本次运行的 JSON 输出
gish -j --show-metadata "任务" | jq .usage # 提取本次运行的汇总用量
```

- stdout / stderr 分离：stdout 只输出用户选择的内容（默认最终回答），可直接管道/重定向；所有错误、警告、修复通知写 stderr
- JSON 模式：用 `-j/--json` 或配置 `[output] format = "json"`，正常结束时输出单个对象 `{"messages":[...],"usage":{...}?}`。
  - `messages` 只含本次运行模型生成的消息，按 `tools`/`thinking` 过滤
  - `--show-metadata`（或 `metadata = true`）才输出汇总 `usage`
  - 在非 JSON 模式下使用 `--show-metadata` 会报错
- `jq` 示例：上方命令使用 [jq](https://jqlang.org/) 提取 `usage` 字段（本次运行的汇总用量）。

退出码

- 0 成功/`--init`/`--version`/无待处理输入；
- 1 运行时错误；
- 2 配置/使用错误；
- 3 配置了正整数 `max_turns` 并达到上限；
- 4 Provider HTTP 非 2xx。

详见 [docs/cli.md](docs/cli.md) 与 [docs/json.md](docs/json.md)。

### 一个有趣的玩法

因为命令是一段文本，LLM 输出的也是文本，那是不是意味着即使不用 shell 工具也能让 LLM“执行”命令？

> [!WARNING]
> 这个玩法会把模型输出直接交给 shell 执行，没有任何确认或沙箱；模型幻觉或提示注入可能执行危险命令。请只在信任模型输出、可承受风险的环境中使用，建议先去掉 `| sh` 人工审查输出。

```sh
gish --init "你只能输出 Bash 命令，不能输出任何文字和代码框" # 写入系统提示词
# 这里的 -nt 参数表示不用工具，直接输出模型的文本
gish -nt "帮我数数当前项目除了注释有多少行 rs 代码" | sh
```

然后 LLM 会输出一段很长的命令，通过管道交给 `sh` 执行并得到结果（示例假设系统提供 POSIX shell；Windows 可使用 Git Bash 等）。如果进一步将这几行命令封装成一个函数，那就成了一个自然语言解释器，把自然语言解释成 shell 命令。

如果你也喜欢用 LLM 和命令行，那我想你一定会喜欢 gish 这个玩具的。

## 工作原理

最基本的工作原理就是向大模型提供商收发数据，并对数据进行简单处理和存储。具体细节可以看由 AI 辅助编写的文档和 git 历史记录，如 [docs/architecture.md](docs/architecture.md)、[docs/context.md](docs/context.md)、[docs/SPEC.md](docs/SPEC.md) 等；其中 [docs/SPEC.md](docs/SPEC.md) 是贯穿始终的需求文档，可以通过查看它的历史记录串联完整开发过程——从需求文档到当前项目主要是通过对话让 AI 生成的，只有少量手动修改。

## 已知边界与注意事项

- 模型可执行任意 shell 命令（包括修改上下文文件中的 system）；system 哈希检查只在结束时 stderr 警告，不阻止、不还原，也没有沙箱/审批流。
- 上下文历史会全部发送给所配置的 API，不要放入不希望外传的敏感信息；`gish.toml` 含密钥，请加入 `.gitignore` 并限制权限。
- `api_key` 混淆不是加密（同机可还原），换机/重装后无法解密，需要重新填回明文（`obfuscate_api_key = false` 只关闭自动写回，不能解密已有密文）。
- 当前不支持流式输出、并行工具调用（多个 `tool_calls` 只执行第一个）、自动上下文压缩、session 数据库、TUI；超长会话需手工精简上下文。
- 同一上下文文件并发运行没有文件锁，结果不保证；多个 agent 请使用独立上下文文件与工作目录。模型可通过 shell 递归调用 gish，但没有递归深度或预算限制。
- 仅实测 [DeepSeek](https://www.deepseek.com/)；其他 [OpenAI](https://platform.openai.com/docs/api-reference/chat) 兼容厂商需自行确认认证、端点路径与字段支持；Linux/macOS 路径已实现但本仓库在 Windows 上测试。

完整的已知边界、注意事项与说明见 [docs/limitations.md](docs/limitations.md)。

## 文档索引

| 文档 | 内容 |
|---|---|
| [docs/guide.md](docs/guide.md) | 最全面的使用教程：所有参数、输入方式、初始化、配置、上下文、输出、多 agent |
| [docs/cli.md](docs/cli.md) | CLI 参数、冲突规则、输入处理、颜色与退出码、错误信息 |
| [docs/config.md](docs/config.md) | 配置查找与层级、四表字段、模板、模型名称、`api_key` 混淆 |
| [docs/context.md](docs/context.md) | 上下文 JSONL 格式、消息字段、自动修复与 `[repair]`、system 哈希 |
| [docs/shell.md](docs/shell.md) | shell 工具契约、超时、进程树、截断、跨平台解析与 PowerShell 5.1 兼容层 |
| [docs/json.md](docs/json.md) | JSON 输出结构、messages 过滤规则、汇总 usage |
| [docs/architecture.md](docs/architecture.md) | 模块职责、依赖方向、数据流与关键设计决定 |
| [docs/limitations.md](docs/limitations.md) | 已知边界、注意事项与说明完整清单 |
| [docs/testing.md](docs/testing.md) | 测试分层、覆盖范围与检查命令 |
| [docs/design-notes.md](docs/design-notes.md) | 设计参考来源与取舍理由 |
| [docs/publishing.md](docs/publishing.md) | crates.io / GitHub Releases 发布与 GitHub Actions 自动化指南 |
| [docs/SPEC.md](docs/SPEC.md) | 需求与设计约束（各专题文档为唯一契约来源） |

## 自问自答

### 为什么要叫 gish？

来源于 “Ghost In the SHell” 中几个开头字母的组合，刚好看了《攻壳机动队》，感觉这个名字很符合 LLM 现在的状态：LLM 就像一个没有躯壳的灵魂，而 shell 就像它的躯壳，让它能操控电脑。

### 是否会继续更新新功能？

除非想到或借鉴到更好的设计，或遇到重大修复，才可能会更新。如无必要，勿增实体；大家可以 fork 到自己仓库里让 AI 帮忙添加想要的功能，但我更鼓励大家用 shell 或其他命令行工具组合出自己想要的功能，而不是让 gish 的功能膨胀。

### 是否会添加 Anthropic 的 API 的支持？

暂时不考虑，大家可以 fork 之后自己根据需求添加支持。

### 这个项目是如何开发的？

灵感方面，从接触到 [pi](https://github.com/earendil-works/pi) 之后就认为极简 harness 是一个不错的想法：既能节省 token，又能充分发挥模型的智慧。但当时并不觉得模型只用一个 shell 工具就能完成所有任务，还想过是否能只给一个 Python 解释器，然后借助 Python 的生态优势完成所有任务？后来发现，用 Python 制作完成任务所需的所有工具，不就相当于让模型自己制作 skills 吗？而且 skills 的数量还会不断增加，模型经常在制作完工具之后就忘了自己的任务是什么。最后我得出的结论是：中途制作工具污染了模型的上下文，从而导致模型性能下降。

随后，[FreeHand](https://github.com/microsoft/FreeHand) 的出现表明现在的 agents 其实可以只用一个 bash 工具就很好地完成任务。gish 的设计有很多地方参考了 [FreeHand](https://github.com/microsoft/FreeHand) 和 [pi](https://github.com/earendil-works/pi) 的设计，我让 AI 写到了 [docs/design-notes.md](docs/design-notes.md) 里面。

实现方面，我主要负责想法、设计和审查，代码和文档（中文 README 是我写的）基本上都是用 [DeepSeek](https://www.deepseek.com/) + [pi](https://github.com/earendil-works/pi) 完成的。后续我会尝试指挥 AI 用 gish 做更多实验，探索 LLM 的边界和能力。

## 感谢

感谢所有相关的开源项目和大模型及其研究，感谢所有无私的分享，希望这个项目也能帮助到大家或给大家提供一些灵感。
