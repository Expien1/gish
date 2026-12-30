# gish 使用指南

面向使用者的完整操作说明。需求与边界见 [SPEC.md](SPEC.md)；精确契约见 [cli.md](cli.md)、[config.md](config.md)、[context.md](context.md)、[shell.md](shell.md)。

## 1. 心智模型

gish 是一次性命令，不是常驻聊天程序：

```text
gish.jsonl ──► gish 读取整个文件作为对话历史
                │
                ├─ 追加你这次提供的 user 消息（可选）
                ├─ 请求模型；模型可调用唯一工具 shell
                ├─ 把 assistant 消息与 tool 结果追加回 gish.jsonl
                └─ 把模型最终文本打印到 stdout 后退出
```

- 持久状态只有上下文 JSONL 文件（默认 `gish.jsonl`，可用 `-c/--context-jsonl` 换路径），你随时可以打开编辑、删行、备份。
- 每次运行就是"继续这段对话"；没有 session 数据库、没有隐藏状态。
- 模型只有 `shell` 工具；工具定义硬编码在程序里，改动 JSONL 无法改变模型能力边界。

## 2. 安装

需要 Rust 工具链（edition 2024+，推荐最新 stable）。

```bash
cargo build --release
# Linux/macOS: target/release/gish
# Windows:     target\release\gish.exe
```

把二进制所在目录加入 `PATH`，或直接用完整路径调用。检查安装：`gish --version`（或 `gish -v`）。构建度量见 [README](../README.md#构建与度量)。

## 3. 配置与 API Key

API key 写在 TOML 配置文件里，不再使用环境变量。最简 `gish.toml`（放在当前目录或任一上级目录，向上查找到 git 根为止）：

```toml
[provider]
api_key = "sk-你的key"
base_url = "https://api.deepseek.com"
model = "deepseek-flash"
reasoning_effort = "high"   # 可选
max_tokens = 4096           # 可选：限制单次回复 token 上限

[runtime]
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"  # 可选；不填自动探测并写回绝对路径
max_turns = 0               # 可选：单次运行最大模型请求轮数；0 = 无限（默认）
enable_tools = true         # 可选：false 时不发 tools、不执行工具（纯文本聊天）

[output]
format = "text"             # text | json
metadata = false            # 仅 json：输出汇总 usage（token/cache）
tools = "off"               # off | call_only | all
thinking = false            # 是否输出 reasoning_content
color = "auto"              # auto | always | never

[repair]
invalid_lines = true        # 可选：删除首行后的非法 JSON 行并写回；false = 报错退出 1
tool_pairing = true         # 可选：删除不配对的 tool / tool_calls 并写回；false = 报错退出 1
```

字段分成四个表：`[provider]` 放模型/端点/密钥，`[runtime]` 放执行环境（shell、轮数上限、工具开关），`[output]` 集中输出策略，`[repair]` 放上下文自动修复开关。`shell` 可填可执行文件路径或 PATH 中的名称，首次解析后会以绝对路径写回 `[runtime] shell`，之后不再探测；它同时决定 `shell` 工具 description 中向模型展示的 `Current shell: <路径> (<类型>).`，让模型第一轮就知道该用什么语法。

- 默认查找顺序：用户级 `~/.config/gish/config.toml`（或 `$XDG_CONFIG_HOME/gish/config.toml`）→ 最近的 `gish.toml`（优先级更高）；字段逐级覆盖。
- 用 `-f/--config <path>` 指定配置文件时，只使用内置默认值 + 该文件，不再读默认 `gish.toml`/用户配置。想用不同模型就准备多个文件：`gish -f pro.toml "任务"`。
- `--model` 参数已移除，模型只由配置文件决定。
- 配置里没有 `api_key`（或为空串）时，在写文件、发请求之前以退出码 2 退出并提示 `gish: api_key not set in config`。
- 哪些模型字段值得配置、为什么暂不加入 `temperature`/`thinking` 等，见 [config.md](config.md#模型相关配置为什么加这些为什么不加那些)。
- 配置文件包含密钥：请把它加入 `.gitignore`，不要提交；gish 不会把 key 写进 stdout、JSONL 或日志。明文 `api_key` 首次运行后默认会被混淆写回为 `gish-enc:...`（绑定当前机器，`[runtime] obfuscate_api_key = false` 可关闭写回），换机后需重新填入明文 key，详见 [config.md](config.md#api_key-混淆)。
- `gish --init` 生成配置模板（已有 `gish.toml` 不覆盖）：`[runtime]`、`[output]`、`[repair]` 显式填入 gish 自己的全部默认值（探测到的 shell 路径、`max_turns=0`、`obfuscate_api_key=true`、`enable_tools=true`、`format="text"`、`metadata=false`、`tools="off"`、`thinking=false`、`invalid_lines=true`、`tool_pairing=true`）；`[provider]` 字段默认全部注释掉，表示它们是 provider 侧设置而非 gish 运行默认值（省略时 gish 内置回退 `base_url`/`model`），需要手动取消注释填入 `api_key` 等。不提供 `--api-key`，避免密钥留在 shell 历史/进程列表。设计意图与字段说明见 [config.md](config.md#设计意图)。

## 4. 第一次运行

```bash
# 1. 初始化：未指定路径时创建 gish.jsonl，同时生成 gish.toml 配置模板（均不覆盖已有文件）
#    stderr 会提示下一步：填写 [provider] api_key，然后运行 gish "your task"
gish --init
# 或指定自定义上下文/配置路径
gish --init -c work.jsonl -f my.toml
# 或用文件作为 system 提示词（不指定时使用内置默认提示词）
gish --init prompt.txt

# 2. 发起任务（四种输入方式任选其一）
gish "列出当前目录的 .rs 文件并总结"
gish --input "列出当前目录的 .rs 文件并总结"
gish --input prompt.txt
gish prompt.txt
echo "解释 src/main.rs" | gish
```

选项可以写在消息之前或之后；消息本身以 `-` 开头时用 `--` 结束选项解析。

`--init` 生成的模板是一行 system 消息，内容只是起点，可按需修改；`gish --init <file>` 可直接用文件全文作为 system 消息。stdout 只有模型最终回答，可直接接管道：

```bash
gish "总结这个仓库" > answer.txt
gish "总结这个仓库" | head -20
```

输出粒度由 `--show-tools`（`off`/`call_only`/`all`）、`--show-thinking`、`--show-metadata`（仅 JSON）控制；详见 [第 8 节](#8-输出与过程观察) 与 [json.md](json.md)。

## 5. 日常使用

### 5.1 继续对话

使用同一个上下文文件再执行一次并给出新输入即可。gish 加载全部历史、追加新 user 行、继续调用工具，直到给出最终文本。默认文件是当前目录的 `gish.jsonl`：

```bash
gish "继续上一步"
gish -c work.jsonl "继续上一步"
```

### 5.2 输入来源对照

| 途径 | 用法 | 说明 |
|---|---|---|
| 位置参数 | `gish "做 X"` / `gish prompt.txt` | 内容若恰好是**已存在的文件路径**则读取文件全文，否则按字面文本。多个参数先以空格连接 | 
| `--input` | `gish --input "做 X"` / `gish --input prompt.txt` | 与位置参数语义完全相同；没有简写 |
| 管道/重定向 | `cat task.txt \| gish` | stdin 非终端且非空时读取全文 |
| JSONL 末尾待处理 user | 手动向文件末尾追加 `{"role":"user","content":"..."}` 后运行 `gish` | 没有其他输入且最后一条消息是 user 时自动继续；否则退出 0 并提示无输入 |

一次运行只接受**一种**来源；同时提供多种（例如 `--input "a"` 加位置参数 `"b"`，或输入加管道）会以退出码 2 报错，不会合并或猜测。成功识别的输入会被包装为 `{"role":"user","content":"..."}` 追加到文件末尾（追加，不替换）。

注意：若想发送的字面文本恰好等于当前目录某个文件名，请改用管道 stdin 或手动追加 JSONL 行，避免被当作文件读取。

### 5.3 常用简写

| 长参数 | 简写 |
|---|---|
| `--context-jsonl` | `-c` |
| `--config` | `-f` |
| `--init` | `-i` |
| `--version` | `-v` |
| `--json` | `-j` |
| `--show-tools` | 无（取值 off/call_only/all） |
| `--no-tools` | `-nt`（关闭工具调用，纯文本聊天） |
| `--show-thinking` | 无 |
| `--show-metadata` | 无（仅 JSON） |
| `--color` | 无（取值 auto/always/never） |
| `--input` | 无（可选参数，默认不填） |
| `--init <file>` | 位置参数，可选（默认使用内置提示词） |
| `--help` | `-h` |

### 5.4 模型字段的通用性

`api_key`、`base_url`、`model`、`max_tokens` 在 OpenAI 兼容厂商中较常见，但细节有差异（Azure 认证头/路径、OpenAI 新推理模型改用 `max_completion_tokens`、Anthropic 原生协议不同等）；`reasoning_effort` 通用性最低（Anthropic 用 `thinking` + budget，Gemini 用 `thinkingConfig`，很多兼容网关忽略或拒绝未知字段）。gish 目前仅实测 DeepSeek；切换到其它厂商前请先确认认证方式、路径、`tools` 支持与上述字段兼容性。

## 6. 编辑上下文 JSONL

每行一个 JSON 对象，例如一次带工具调用的对话：

```json
{"role":"system","content":"You are gish, a terminal assistant. ..."}
{"role":"user","content":"列出 .rs 文件"}
{"role":"assistant","content":null,"reasoning_content":"...","tool_calls":[{"id":"call_1","type":"function","function":{"name":"shell","arguments":"{\"command\":\"Get-ChildItem -Filter *.rs\"}"}}]}
{"role":"tool","tool_call_id":"call_1","content":"exit_code: 0\nstdout:\ndemo.rs\n[exit 0, 0.2s]"}
{"role":"assistant","content":"当前目录有一个 demo.rs。","reasoning_content":"..."}
```

你可以：

- **删除失败的中间轮次**：删掉某一组 `assistant`(`tool_calls`) + 对应 `tool` 消息后，重新运行并给出新输入，模型会基于剩余历史继续。
- **自动修复配对**：如果只删了同一对中的任意一条（或只删了 assistant 的 `tool_calls`，或只删了 `tool` 结果），gish 加载时自动删除缺失的另一半并原子写回文件，同时在 stderr 逐条警告修复了哪一行。多 `tool_calls` 中只缺失部分时，保留匹配成功的对，删除未匹配的调用与孤儿响应；assistant 若因此没有 `tool_calls` 且无文本则整行删除，有文本则保留为纯文本回答。规则与警告格式见 [context.md](context.md#上下文自动修复删除优先)。
- **手动准备输入**：在文件末尾追加 `{"role":"user","content":"继续..."}`，然后直接运行 gish。
- **编辑 system**：第一行是什么就是什么。运行期间若 system 被改（例如模型通过 shell 修改），结束时会警告 `system message was modified during this run; review the context file`，不还原、不阻止。非第一行的 `system` 行会被忽略并警告。
- **非法行**：除首行外的非法 JSON/无法解析为 message 的行会被删除并原子写回，同时 stderr 警告行号与原因；未知 `role` 等不确定项不删、原样交给 API 报错；空行忽略。首行必须是合法的 system 消息，否则报错退出 1。

编辑时避免把 `tool_call_id` 改成不匹配的值——自动修复会把它当作孤儿删除。

## 7. Shell 工具行为

- 每次调用在独立进程中执行，工作目录继承 gish 的当前目录（`cd` 不会保留到下一次调用）；stdin 指向空设备，命令不会等待输入。
- 非零退出码是正常结果，模型会看到 `exit_code: N`；只有 shell 无法启动时才是工具错误。
- 输出为 stdout + stderr 合并文本；超过 100,000 字符时中间截断，完整输出路径附在 tool result 末尾。
- 默认超时 600 秒，模型可传 `timeout_s`（1–3600）；越界会被拒绝且命令不执行；超时会杀掉整个进程树。
- Windows 自动选用 `pwsh`（若在 PATH 中）否则 `powershell.exe`；Unix 使用 `$SHELL`（默认 `bash`）。PowerShell 5.1 下强制 UTF-8 输出，包括语法错误信息。详见 [shell.md](shell.md)。

## 8. 输出与过程观察

stdout 只输出用户选择的内容，stderr 只输出诊断（警告、修复通知、错误）。输出控制分三类，彼此独立，**只影响输出，不影响 shell 执行与 `gish.jsonl` 持久化**：

| 控制 | 纯文本（默认） | JSON（`-j/--json` 或 `[output] format = "json"`） |
|---|---|---|
| 模型回复 | 最终回答始终输出；`--show-thinking` 时先输出 `reasoning_content` | `messages` 始终包含最终 assistant；`--show-thinking` 时 assistant 含 `reasoning_content` |
| 工具信息 | `--show-tools call_only` 只输出命令原文；`all` 输出命令 + 模型可见工具结果（含状态行/截断标记，与模型看到一致）；`off`（默认）不输出 | 同 `tools` 过滤：`off` 只含最终 assistant；`call_only` 加 assistant `tool_calls` 消息；`all` 再加 `tool` 消息（内容为模型可见结果） |
| 附带信息 | **不输出**任何 token/cache/耗时；`--show-metadata` 在纯文本下报错退出 2 | `--show-metadata` 时顶层多一个汇总 `usage`（`prompt_tokens`/`completion_tokens`/`prompt_cache_hit_tokens`/`prompt_cache_miss_tokens`） |

- 纯文本可**实时**输出：`reasoning_content`、工具命令、模型可见工具结果在产生时立即写 stdout，最终回答在最后；块之间换行分隔；**不添加 `gish>`/`gish<`/`timeout=`/`exitcode=`/`summary` 等 gish 自造装饰**。命令解析失败时输出原始 arguments。需要精确区分内容类型请用 JSON。
- JSON 在正常结束时（得到最终回答，或达到配置的 `max_turns`）输出**单个紧凑 JSON 对象**；未启用 `--show-metadata` 时顶层只有 `messages`。schema、过滤规则与示例见 [json.md](json.md)。
- JSON 模式错误只写 stderr，stdout 保持纯净（错误前未输出任何 JSON）；退出码 0/1/2/3/4 不变。
- 模型思考 `reasoning_content` 无论是否显示都会原样保存到上下文并回传；默认输出不包含它。
- 默认不输出任何 progress/metadata；需要 usage/cache 统计时用 JSON + `--show-metadata` 自行读取/计算。
- **颜色**：`--color auto`（默认）只对终端着色（重定向/管道自动关闭；`NO_COLOR` 非空或 `TERM=dumb` 时关闭）；`always` 强制、`never` 关闭。reasoning 暗色、工具命令青色、stderr 错误红色、警告/修复通知黄色、最终回答与工具结果保持默认色；JSON stdout 永不着色（stderr 仍按设置着色）。

## 9. 退出码与排错

| 码 | 含义 | 常见处理 |
|---|---|---|
| 0 | 成功 / `--init` / `--version` / 无待处理输入 | 正常 |
| 1 | 运行时错误：I/O、JSONL 解析、provider 响应解析/网络错误 | 看 stderr 提示后重试 |
| 2 | 配置/使用错误：缺 `api_key`、配置缺失/非法、上下文文件不存在、多输入来源、`--init` 目标已存在、`--show-metadata` 配纯文本、`--json` 与 `--init`/`--version` 冲突 | 按提示修正 |
| 3 | 配置了正整数 `[runtime] max_turns` 并达到上限仍未得到最终文本（默认无限，不触发） | 查看 JSONL 末尾 tool result 与 stderr 摘要，缩小任务或调大/设 0 取消上限后继续 |
| 4 | Provider 返回 HTTP 非 2xx | stderr 有状态码与响应体前 500 字符；常见：模型名不存在、余额不足、请求体被 API 拒绝 |

常见现象：

- 无输出且退出 0：stderr 有 `no pending user input...`，说明没有新输入且末尾不是 user；提供输入后再运行。
- 提示 `gish: api_key not set in config`：在 `gish.toml`（或 `-f` 指定的文件）里配置 `api_key`。
- 首次请求 HTTP 400 且提示 tool 消息不匹配：正常加载会自动修复配对；若仍失败，查看 stderr 的修复警告或手工检查。
- 中文乱码：Windows PowerShell 5.1 已由兼容层处理；若仍出现，检查是否使用了其他 shell 或输出被外部工具再次转码。

## 10. 多 agent 与递归派发

### 10.1 并行多个独立 agent（推荐）

每个 agent 使用独立的上下文文件与独立工作目录：

```bash
(cd workA && gish "任务 A") &
(cd workB && gish "任务 B") &
wait
```

互不干扰，可并行。每个目录各自读取自己的 `gish.toml`（或显式 `-f` 指定配置）。**不要**让两个进程共享同一个上下文文件：gish 没有文件锁，并发追加可能交错，结果不可靠。

### 10.2 让 agent 递归调用 gish 派发子 agent

模型可以通过 shell 直接运行 gish。子进程会读取其工作目录向上找到的 `gish.toml`；如果子任务在不同目录或需要不同配置，在命令里加 `-f <config>`。准备子任务的上下文后，在父任务中描述命令即可：

```bash
# 子 agent 的上下文（待处理 user）
gish --init -c child.jsonl
printf '{"role":"user","content":"只回复 CHILD_OK"}\n' >> child.jsonl

# 父 agent 被要求运行：
#   /path/to/gish -c child.jsonl
gish "请用 shell 运行 <gish 路径> -c child.jsonl 并把 stdout 原样回复给我"
```

实测两级递归可用（parent → child → grandchild）。注意：没有递归深度限制或 token 预算控制，每层都会增加请求与费用；应在 prompt 中明确子任务边界。更多实测数据见 [experiments.md](experiments.md)。

## 11. 安全边界与限制

设计参考来源与取舍见 [design-notes.md](design-notes.md)。

- 模型可以执行任意 shell 命令，包括修改上下文文件本身。system 哈希检查只在运行结束时发出警告，不阻止、不还原。请只在信任的环境与任务中使用，并在运行后检查警告。
- `gish.toml` 保存 API key：注意文件权限与版本控制，不要提交真实密钥。
- 轮数默认无限：`[runtime] max_turns = 0`（或省略）不设上限，需要防失控时设正整数；超时/截断常量仍不可配置。
- v1 不支持流式输出、并行工具调用（多个 `tool_calls` 只执行第一个并警告）、沙箱/审批流、session 恢复。
- 上下文中的历史会全部发送给 DeepSeek API；不要放入你不希望外传的敏感信息。

## 12. 验证安装与行为

```bash
cargo test                    # 单元 + CLI + 本地 mock 端到端测试，不消耗 API 配额
GISH_INTEGRATION=1 DEEPSEEK_API_KEY=... cargo test --test integration -- --nocapture   # 真实 API 闭环（测试把 key 注入临时 gish.toml）
```

测试覆盖范围见 [testing.md](testing.md)。
