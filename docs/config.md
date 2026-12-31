# 配置

需求依据见 [SPEC.md：配置](./SPEC.md#6-配置)。配置分为四个表：`[provider]`（模型/端点/密钥）、`[runtime]`（执行环境）、`[output]`（输出策略）、`[repair]`（上下文自动修复开关）。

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
                              # 首次运行后默认会混淆写回为 gish-enc:<salt>:<base64url>（见下）
base_url = "https://api.deepseek.com"
model = "deepseek-flash"
reasoning_effort = "high"     # 可选：minimal|low|medium|high|xhigh|max|ultra
max_tokens = 4096             # 可选：单次回复 completion token 上限，正整数；不填不传

# 运行环境（gish 自身运行默认值）
[runtime]
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"  # 可选：shell 路径或名称；空/不填自动探测
max_turns = 0                 # 可选：单次运行最大模型请求轮数；0 = 无限（默认），正整数 = 硬上限
obfuscate_api_key = true      # 可选：true（默认）时把明文 api_key 混淆后写回配置文件
enable_tools = true           # 可选：false 时不发 tools、不执行工具（纯文本聊天）

# 输出策略（强调输出相关配置）
[output]
format = "text"               # text | json（text 为默认；-j/--json 可强制为 json）
metadata = false              # 仅 json 格式有效：true 时输出汇总 usage（token/cache）
tools = "off"                 # off | call_only | all；见下方
thinking = false              # true 时在输出中包含模型 reasoning_content
color = "auto"                # auto | always | never（仅文本输出；JSON stdout 永不着色）

# 上下文自动修复（默认均 true；false 时遇到对应问题直接报错退出 1，不修改文件）
[repair]
invalid_lines = true          # 删除首行之后的非法 JSON 行并写回
tool_pairing = true           # 删除不配对的 tool / tool_calls 并写回
```

- `api_key`：仅从配置文件读取，**不使用环境变量**；不会写入 stdout、JSONL 或日志。缺失/为空时退出 2 并提示 `gish: api_key not set in config`，不发起请求（无待处理输入时直接退出 0，不要求 key）。明文值在首次运行时会按 `[runtime] obfuscate_api_key` 混淆写回，见下方「api_key 混淆」。
- `max_tokens`：可选；限制单轮输出成本，不填则请求不携带该字段。
- `shell`：可写绝对/相对路径（推荐）或 PATH 中的名称（如 `bash`）；支持 `bash`/`zsh`/`sh`/`dash`/`ksh`/`fish`/`ash`（`-c`）、`pwsh`、`powershell.exe`（PowerShell 5.1 UTF-8 兼容层）、`cmd.exe`（`/D /C`）。未知/缺失在启动前以退出码 2 报错。
- `max_turns`：`0`（或省略）= 无限轮（默认）；正整数 = 单次运行最多模型请求轮数（含最终回答轮）。达到上限退出码 3。
- `enable_tools`：默认 `true`。为 `false` 时请求体省略 `tools`/`tool_choice`，模型只做纯文本回复，agent 循环一轮结束；`-nt/--no-tools` 可单次覆盖为 `false`。
- `[repair] invalid_lines` / `tool_pairing`：默认均 `true`。`invalid_lines` 控制首行后非法 JSON 行的删除写回；`tool_pairing` 控制孤儿 `tool`、缺失 `tool` 响应的 `tool_calls`、部分配对等的删除写回。关闭对应项时加载阶段直接报错退出 1（信息含行号与 `repair.<name> is false`），文件保持原样、不请求 API。非第一行 `system` 的忽略警告不属于修复，始终生效。详见 [context.md](context.md#上下文自动修复删除优先)。
- `obfuscate_api_key`：默认 `true`。为 `true` 时明文 `api_key` 会在发起请求前混淆并写回提供该 key 的配置文件；已混淆的 key 无论开关如何都会解密使用。为 `false` 时不主动写回。
- `format`：`text` 或 `json`；与 CLI `-j/--json` 同时存在时取 json。
- `metadata`：仅 json 生效；若有效输出格式为 text 且 `--show-metadata`/`metadata = true`，启动前报配置/用法错误（退出 2）。
- `tools`：`off`（默认，不输出工具信息）、`call_only`（只输出工具调用命令）、`all`（调用命令 + 模型可见的工具结果）；不存在只输出结果。纯文本/JSON 输出都遵循此过滤。
- `thinking`：是否输出模型返回的 `reasoning_content`；最终回复始终输出。
- `color`：`auto` 按流判断 TTY（非终端、`NO_COLOR` 非空或 `TERM=dumb` 时关闭）；`always` 强制着色（JSON stdout 除外）；`never` 关闭。无需额外依赖（直接 ANSI，Windows 终端会尝试开启 VT 模式）。
- CLI 的 `--show-metadata` / `--show-tools` / `--show-thinking` 与 `[output]` 对应字段合并：`--show-tools` 显式给出时覆盖配置；bool 开关为逻辑或。
- 解析器支持 `[provider]`/`[runtime]`/`[output]`/`[repair]` 表、`#` 注释、字符串（`\"` `\\` `\n` `\t` 转义）、`true|false`、非负整数；旧表名 `[gish]` 不再识别。

## 模型名称与 reasoning_effort

DeepSeek 当前正式模型名：`deepseek-flash`（DeepSeek-V4.1-Flash）与 `deepseek-v4-pro`（DeepSeek-V4-Pro）；旧名 `deepseek-v4-flash`、`deepseek-v4-flash-vision-exp` 已退役但仍被接受。默认 `model = "deepseek-flash"`；使用其他模型请准备不同配置文件并用 `--config` 选择。

`reasoning_effort` 传入值到实际推理强度的映射：`minimal→low`、`low→low`、`medium→high`、`high→high`、`xhigh→high`、`max→max`、`ultra→max`。DeepSeek 思考模式默认开启、默认 effort 为 `high`；gish 不填该字段时不传，让厂商默认生效。

## 模板与初始化

`gish --init` 在配置不存在时生成模板（已存在不覆盖并在 stderr 提示；`-f` 可指定模板路径）：

- `[runtime]`、`[output]`、`[repair]` 显式写出 gish 自身的全部默认值（探测到的绝对 `shell` 路径、`max_turns=0`、`obfuscate_api_key=true`、`enable_tools=true`、`format="text"`、`metadata=false`、`tools="off"`、`thinking=false`、`color="auto"`、`invalid_lines=true`、`tool_pairing=true`）；
- `[provider]` 字段默认全部注释掉（含 `# api_key`），表示 provider 侧选项而非 gish 运行默认值，用户手动取消注释填写。

## 自动探测 shell 并写回

- 运行 agent 时若 `[runtime] shell` 为空：Windows 按 `pwsh` → `powershell.exe` → 系统目录 PowerShell；Unix 按 `$SHELL` → PATH `bash` 探测绝对路径。
- 有配置文件来源时，解析结果（绝对可执行路径）写回当前生效配置文件的 `[runtime] shell`（`--config` 文件 > 最近项目 `gish.toml` > 已存在用户配置），保留其余内容与注释；名称/相对路径会规范化为绝对路径；文件不可写时 stderr 警告并继续。
- 之后运行不再探测；工具 description 中的 `Current shell: <绝对路径> (<类型>).` 保持稳定，不破坏提示前缀缓存。

## api_key 混淆

默认（`[runtime] obfuscate_api_key = true`）在 `api_key` 仍为明文时，于每次运行发起请求前把它混淆后写回**提供该 key 的配置文件**（`--config` 文件、项目 `gish.toml` 或用户配置），并只替换 `api_key` 这一行，其余配置、注释与行内注释保持不变；其余位置（`--init`、`--version`、无待处理输入等）不触碰 key。

- **存储格式**：`gish-enc:<salt>:<base64url(ciphertext)>`。前缀 `gish-enc:` 表示该值需要解密；无此前缀按明文使用。`salt` 是混淆时的 Unix 纳秒时间戳（十进制，不保密），`<base64url>` 为无填充密文。
- **算法**：`seed = SHA256(machine_id || salt)`；密钥流每块 `SHA256(seed || counter_be_u64)`，截取到与明文等长后逐字节 XOR；`machine_id` 由 `machine-uid` 读取本机系统 ID。解密使用完全相同的过程。已混淆的 key 只能在生成它的同一台机器上解密。
- **定位与错误**：`api_key` 以 `gish-enc:` 开头但格式非法时退出 2（`malformed obfuscated api_key`），不会当作明文；解密结果不是有效 UTF-8 时退出 2（`api_key cannot be decrypted on this machine (machine_id changed or config edited); replace it with the plaintext key`）。若换机/重装后碰巧解出有效 UTF-8 乱码，则表现为 API 返回 HTTP 401（退出 4）。
- **开关**：`obfuscate_api_key = false` 时不写回混淆（保持明文）；但如果文件里已经是混淆值，仍会解密使用且不会改回明文。对已混淆 key 无需也不能用开关跳过解密。
- **恢复/轮换**：把明文 key 填回配置（覆盖混淆串或另起一行），下次运行会按开关自动重新混淆；也可立即执行 `gish --obfuscate-key` 单独完成混淆（忽略 `obfuscate_api_key` 开关、不发请求；已混淆则校验后保持不变）。`--config` 指定的只读文件写回失败只 stderr 警告，本次仍用明文运行。
- **`machine_id` 不确定性**：运行时无法读取时放弃写回并 stderr 警告（仍用明文运行）；显式 `--obfuscate-key` 无法读取或解密已混淆 key 时退出 2。
- **威胁模型**：只防止肩窥、截图、误把配置提交或粘贴导致明文泄露，并让 key 绑定当前机器；**不是加密**——同机能读取 `machine_id` 的人可以还原明文。

## 设计意图

- **四表拆分**：`[provider]` 属模型/协议层，`[runtime]` 属执行环境，`[output]` 集中输出控制，`[repair]` 集中用户数据自动修复开关；输出配置有独立清晰的名字，换模型只需改 provider 或换配置文件。
- **模板默认值显式、provider 注释**：`[runtime]`/`[output]` 是 gish 自身默认行为，显式写出便于发现修改；`[provider]` 是厂商侧设置，gish 仅提供内置回退，注释表示不是 gish 运行默认值。
- **默认无限轮 + 可选 `max_turns`**：固定小上限会截断复杂任务；参考 FreeHand/pi，默认不限制，用户可按无人值守需要设正整数上限（详见 [design-notes.md](design-notes.md)）。
- **不提供 `--api-key`**：避免密钥留在 shell 历史/进程列表；模板注释占位提示手动填写。
- **默认混淆写回**：避免密钥长期以明文留在配置文件；机器绑定 + 时间戳盐避免预制密文搬运；算法保持极简（无额外格式版本/校验字段），机器变化后的恢复动作始终是重填明文，故不加校验标签。
- **输出开关独立**：`metadata`/`tools`/`thinking` 三项正交，只影响 stdout 显示，不影响工具执行与上下文持久化；纯文本不输出 metadata，保持模型内容纯净。

## 模型相关配置：为什么加这些、为什么不加那些

| 字段 | 为什么值得配置 |
|---|---|
| `provider.base_url` / `model` / `api_key` | 切换端点、模型与账号，配合 `-f` 多配置文件使用 |
| `provider.reasoning_effort` | DeepSeek 思考模式推理强度，影响质量/延迟/token 成本；留空用厂商默认 |
| `provider.max_tokens` | 限制单次输出 token，防止成本失控 |
| `runtime.shell` / `max_turns` / `enable_tools` | 固定实际 shell（并写入工具描述）、控制单次运行最大轮数、开启/关闭 shell 工具（纯文本聊天） |
| `output.format` / `metadata` / `tools` / `thinking` / `color` | 选择纯文本/JSON、输出粒度与终端着色，详见 [guide.md](guide.md#8-输出与过程观察) 与 [json.md](json.md) |

暂不支持：`temperature`/`top_p`/`presence_penalty`/`frequency_penalty`（DeepSeek 思考模式不生效）、`thinking`（非当前协议字段）、`tools`/`tool_choice`/并行 `n`（工具 schema 硬编码、v1 不并行）、`stream`（v1 不做流式）。

> 这些字段并非所有 OpenAI 兼容厂商通用（认证头、端点路径、`max_tokens` 命名、`reasoning_effort` 支持度等各有差异），切换前请确认。
