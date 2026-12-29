# 配置

需求依据见 [SPEC.md](./SPEC.md) §6。配置分为三个表：`[provider]`（模型/端点/密钥）、`[runtime]`（执行环境）、`[output]`（输出策略）。

## 配置文件来源

1. 给出 `--config <path>`（`-f`）时：使用**内置默认值 + 该文件**；不再读取默认 `gish.toml` 或用户级配置。文件必须存在且合法。
2. 未给出 `--config` 时，从低到高叠加：
   - 内置默认值
   - 用户级 `$XDG_CONFIG_HOME/gish/config.toml`，否则 `~/.config/gish/config.toml`（Windows 回退 `%USERPROFILE%\.config\gish\config.toml`）
   - 项目级 `gish.toml`：从 cwd 向上查找，遇到包含 `.git` 的目录（检查该目录后停止）或文件系统根为止

逐级覆盖：上层出现的字段覆盖下层，未出现的字段继承下层。缺失的默认配置文件静默忽略；未知 section/key、非法值退出 2。

## 字段

```toml
# 模型/端点（provider 侧选项；模板中默认注释）
[provider]
api_key = "sk-..."            # 实际运行 agent 时必填；缺失/空 -> gish: api_key not set in config
base_url = "https://api.deepseek.com"
model = "deepseek-flash"
reasoning_effort = "high"     # 可选：minimal|low|medium|high|xhigh|max|ultra
max_tokens = 4096             # 可选：单次回复 completion token 上限，正整数；不填不传

# 运行环境（gish 自身运行默认值）
[runtime]
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"  # 可选：shell 路径或名称；空/不填自动探测
max_turns = 0                 # 可选：单次运行最大模型请求轮数；0 = 无限（默认），正整数 = 硬上限

# 输出策略（强调输出相关配置）
[output]
format = "text"               # text | json（text 为默认；-j/--json 可强制为 json）
metadata = false              # 仅 json 格式有效：true 时输出汇总 usage（token/cache）
tools = "off"                 # off | call_only | all；见下方
thinking = false              # true 时在输出中包含模型 reasoning_content
color = "auto"                # auto | always | never（仅文本输出；JSON stdout 永不着色）
```

- `api_key`：仅从配置文件读取，**不使用环境变量**；不会写入 stdout、JSONL 或日志。
- `max_tokens`：可选；限制单轮输出成本，不填则请求不携带该字段。
- `shell`：可写绝对/相对路径（推荐）或 PATH 中的名称（如 `bash`）；支持 `bash`/`zsh`/`sh`/`dash`/`ksh`/`fish`/`ash`（`-c`）、`pwsh`、`powershell.exe`（PowerShell 5.1 UTF-8 兼容层）、`cmd.exe`（`/D /C`）。未知/缺失在启动前以退出码 2 报错。
- `max_turns`：`0`（或省略）= 无限轮（默认）；正整数 = 单次运行最多模型请求轮数（含最终回答轮）。达到上限退出码 3。
- `format`：`text` 或 `json`；与 CLI `-j/--json` 同时存在时取 json。
- `metadata`：仅 json 生效；若有效输出格式为 text 且 `--show-metadata`/`metadata = true`，启动前报配置/用法错误（退出 2）。
- `tools`：`off`（默认，不输出工具信息）、`call_only`（只输出工具调用命令）、`all`（调用命令 + 模型可见的工具结果）；不存在只输出结果。纯文本/JSON 输出都遵循此过滤。
- `thinking`：是否输出模型返回的 `reasoning_content`；最终回复始终输出。
- `color`：`auto` 按流判断 TTY（非终端、`NO_COLOR` 非空或 `TERM=dumb` 时关闭）；`always` 强制着色（JSON stdout 除外）；`never` 关闭。无需额外依赖（直接 ANSI，Windows 终端会尝试开启 VT 模式）。
- CLI 的 `--show-metadata` / `--show-tools` / `--show-thinking` 与 `[output]` 对应字段合并：`--show-tools` 显式给出时覆盖配置；bool 开关为逻辑或。
- 解析器支持 `[provider]`/`[runtime]`/`[output]` 表、`#` 注释、字符串（`\"` `\\` `\n` `\t` 转义）、`true|false`、非负整数；旧表名 `[gish]` 不再识别。

## 模板与初始化

`gish --init` 在配置不存在时生成模板（已存在不覆盖并在 stderr 提示；`-f` 可指定模板路径）：

- `[runtime]`、`[output]` 显式写出 gish 自身的全部默认值（探测到的绝对 `shell` 路径、`max_turns=0`、`format="text"`、`metadata=false`、`tools="off"`、`thinking=false`、`color="auto"`）；
- `[provider]` 字段默认全部注释掉（含 `# api_key`），表示 provider 侧选项而非 gish 运行默认值，用户手动取消注释填写。

## 自动探测 shell 并写回

- 运行 agent 时若 `[runtime] shell` 为空：Windows 按 `pwsh` → `powershell.exe` → 系统目录 PowerShell；Unix 按 `$SHELL` → PATH `bash` 探测绝对路径。
- 解析结果（绝对可执行路径）写回当前生效配置文件的 `[runtime] shell`（`--config` 文件 > 最近项目 `gish.toml` > 已存在用户配置），保留其余内容与注释；名称/相对路径会规范化为绝对路径；文件不可写时 stderr 警告并继续。
- 之后运行不再探测；工具 description 中的 `Current shell: <绝对路径> (<类型>).` 保持稳定，不破坏提示前缀缓存。

## 设计意图

- **三表拆分**：`[provider]` 属模型/协议层，`[runtime]` 属执行环境，`[output]` 集中输出控制；输出配置有独立清晰的名字，换模型只需改 provider 或换配置文件。
- **模板默认值显式、provider 注释**：`[runtime]`/`[output]` 是 gish 自身默认行为，显式写出便于发现修改；`[provider]` 是厂商侧设置，gish 仅提供内置回退，注释表示不是 gish 运行默认值。
- **默认无限轮 + 可选 `max_turns`**：固定小上限会截断复杂任务；参考 FreeHand/pi，默认不限制，用户可按无人值守需要设正整数上限（详见 [design-notes.md](design-notes.md)）。
- **不提供 `--api-key`**：避免密钥留在 shell 历史/进程列表；模板注释占位提示手动填写。
- **输出开关独立**：`metadata`/`tools`/`thinking` 三项正交，只影响 stdout 显示，不影响工具执行与上下文持久化；纯文本不输出 metadata，保持模型内容纯净。

## 模型相关配置：为什么加这些、为什么不加那些

| 字段 | 为什么值得配置 |
|---|---|
| `provider.base_url` / `model` / `api_key` | 切换端点、模型与账号，配合 `-f` 多配置文件使用 |
| `provider.reasoning_effort` | DeepSeek 思考模式推理强度，影响质量/延迟/token 成本；留空用厂商默认 |
| `provider.max_tokens` | 限制单次输出 token，防止成本失控 |
| `runtime.shell` / `max_turns` | 固定实际 shell（并写入工具描述）、控制单次运行最大轮数 |
| `output.format` / `metadata` / `tools` / `thinking` / `color` | 选择纯文本/JSON、输出粒度与终端着色，详见 [guide.md](guide.md#8-输出与过程观察) 与 [json.md](json.md) |

暂不支持：`temperature`/`top_p`/`presence_penalty`/`frequency_penalty`（DeepSeek 思考模式不生效）、`thinking`（非当前协议字段）、`tools`/`tool_choice`/并行 `n`（工具 schema 硬编码、v1 不并行）、`stream`（v1 不做流式）。

> 说明：这些字段并非所有 OpenAI 兼容厂商通用；`reasoning_effort` 通用性最低，详见 [guide.md](guide.md) 的「模型字段的通用性」。
