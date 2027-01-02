# 配置

需求见 [SPEC.md：配置](./SPEC.md#6-配置)。配置分四张表：`[provider]`（模型/端点/密钥及透传）、`[runtime]`（执行环境）、`[output]`（输出策略）、`[repair]`（上下文自动修复开关）。设计理由见 [design-notes.md](design-notes.md)。

## 来源与分层（逐键）

使用 `--config <path>`（`-f`）时：使用**内置默认值 + 该文件**；文件必须存在且合法，既不读取默认 `gish.toml`，也不读取用户配置。

未给出 `--config` 时，从低到高叠加：

1. 内置默认值（`[runtime]`/`[output]`/`[repair]` 的值；`[provider]` 键未设置——gish 对 `base_url`/`model` 没有厂商默认值）
2. 用户配置：`$XDG_CONFIG_HOME/gish/config.toml`，否则 `~/.config/gish/config.toml`（Windows 回退 `%USERPROFILE%\.config\gish\config.toml`）
3. 最近的 `gish.toml`：从 cwd 向上查找，直到遇到包含 `.git` 的目录（检查该目录后停止）或文件系统根
4. 本次运行的 CLI 覆盖（见下）

缺失的配置文件静默忽略。未知 section、`[runtime]`/`[output]`/`[repair]` 中的未知键或非法值以退出码 2 退出；`[provider]` 中的未知键是合法的透传。当运行将要发送请求时，缺失/空的 `base_url`（除非设置了 `endpoint`）或 `model` 会报错。

**每个键都独立继承与覆盖**；上层只修改它实际设置的键（不会整表替换）：

| 键类型 | 合并规则 | 上层能否清空/取消设置？ |
|---|---|---|
| 标量 `[provider]` 字符串（`api_key`、`base_url`、`model`、`endpoint`） | 上层非空时覆盖 | **不能**：空字符串（`base_url = ""`）解析为“未设置”，保留下层值（这也是 `--init` 模板在填写前就能解析的原因）。请编辑下层或使用 `-f`。 |
| `[provider] headers` | 按请求头名称合并；上层覆盖同名项，其他请求头继承 | 不能 |
| `[provider]` 透传键（`thinking`、`reasoning_effort`、`max_tokens`、`temperature` 等） | 按顶层键合并；上层**整体替换该值**（浅合并：嵌套对象不做深度合并） | 不能 |
| `[runtime] shell` | 上层非空时覆盖 | 不能（空字符串保留继承值） |
| 布尔值（`obfuscate_api_key`、`enable_tools`、`save_context`、`metadata`、`thinking`、`stream`、`invalid_lines`、`tool_pairing`） | 上层覆盖 | 能：`false` 是真正的值，可覆盖下层的 `true` |
| `[runtime] max_turns` | 上层覆盖 | 能：`0` 是真正的值（表示无限），可覆盖下层的正整数上限 |
| `[output]` 枚举（`format`、`tools`、`color`） | 上层覆盖 | 不适用 |

示例：用户配置设置 `base_url` 和 `model`；项目 `gish.toml` 只设置 `model` → 生效配置使用项目的 `model` + 用户的 `base_url`。如果项目还设置 `thinking = { type = "disabled" }`，它会替换整个用户 `thinking` 对象，但用户同级的 `temperature` 仍被继承。

CLI 覆盖（在配置分层之后应用，仅本次运行）：

- CLI 值是**三态覆盖**：给出时在两个方向上覆盖配置值；省略时采用配置值。`--format <text|json|jsonl>` 覆盖 `format`；`--tool-output <MODE>` 覆盖 `tools`；`--color <MODE>` 覆盖 `color`；
- `--stream`/`--no-stream` 覆盖 `stream`；`--thinking-output`/`--no-thinking-output` 覆盖 `thinking`；`--metadata-output`/`--no-metadata-output` 覆盖 `metadata`；`--tools`/`--no-tools` 覆盖 `enable_tools`；`--save`/`--no-save` 覆盖 `save_context`。CLI 上同时给出对立参数对是用法错误；
- 生效的结构化格式（`json`/`jsonl`）与生效的 `stream = true` 组合会被拒绝（`streaming output cannot be combined with JSON output`），涵盖 `--format json`/`jsonl` 配 `[output] stream = true` 以及 `--stream` 配 `[output] format = "json"`/`"jsonl"`；`--metadata-output` 要求生效的 `json` 输出。

写回目标：

- `api_key` 混淆写回提供生效 key 的配置文件（设置 `api_key` 的最高层）；
- 自动探测到的绝对 shell 路径写回优先级最高的现有配置文件（项目 `gish.toml` 优先于用户配置，或 `--config` 文件），不一定是提供 `shell` 的那一层；
- 两者都只改写受影响的行并保留其余内容；写回失败会警告并继续（显式 `--obfuscate-key` 写回失败退出 1）。

## 字段

```toml
# Provider（除注明外均必填；gish 无厂商默认值）
[provider]
api_key = "sk-..."            # 运行 agent 时必填；缺失/空 -> gish: api_key not set in config
                              # 首次运行后混淆写回为 gish-enc:<salt>:<base64url>（见下）
base_url = "https://api.deepseek.com"   # 未设置 endpoint 时必填；不含 /chat/completions 的 API 基础 URL
model = "deepseek-flash"      # 必填；模型名称
# endpoint = "https://host/v1/chat/completions"   # 可选：完整 URL 覆盖（优先于 base_url）
# [provider] 中的其他键都会原样合并进请求体（透传），
# 例如常见可选字段（厂商专属字段见 templates/providers/<vendor>.toml）：
# reasoning_effort = "high"
# max_tokens = 4096
# thinking = { type = "enabled", clear_thinking = false }
# enable_thinking = true
# temperature = 0.7
# stop = ["###"]
headers = { "X-Custom" = "value" }   # 可选：额外 HTTP 请求头（字符串内联表）

# 运行环境
[runtime]
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"  # 可选：shell 路径/名称；为空/未设置时自动探测
max_turns = 1024              # 每次运行最大模型请求轮数（默认 1024）；0 = 无限
max_tool_result_chars = 20000 # 单条工具结果最多保留的字符数（默认 20000）；0 = 无限
obfuscate_api_key = true      # true（默认）时混淆明文 api_key 并写回
enable_tools = true           # false 时省略 tools 且不运行工具（纯文本聊天）
save_context = true           # false = 不把本次运行的消息或修复写入上下文文件

# 输出策略
[output]
format = "text"               # text | json | jsonl（默认 text；--format 覆盖）
metadata = false              # 仅 JSON：输出汇总 usage（token/缓存）
tools = "off"                 # off | call_only | all
thinking = false              # 输出中包含模型 reasoning_content
stream = false                # 增量流式输出纯文本（不能与 json/jsonl 输出同用）
color = "auto"                # auto | always | never（仅文本；JSON stdout 永不着色）

# 上下文自动修复（默认均为 true；为 false 时对应问题报错退出 1，不修改文件）
[repair]
invalid_lines = true          # 删除第 1 行之后的非法 JSON 行并写回
tool_pairing = true           # 删除未配对的 tool / tool_calls 消息并写回
```

- `api_key`：只从配置读取，**不使用环境变量**；从不写入 stdout、JSONL 或日志。缺失/空以退出码 2 退出（`gish: api_key not set in config`）且不发送请求（无待处理输入时不需要 key，直接退出 0）。明文会在首次运行时按 `[runtime] obfuscate_api_key` 混淆写回；见下文 “api_key 混淆”。
- `base_url` / `model`：当运行将要发送请求时**必填**（设置了 `endpoint` 时可省略 `base_url`）。缺失/空会在任何请求之前以退出码 2 退出（`gish: base_url not set in config` / `gish: model not set in config`）（无待处理输入仍退出 0）。空字符串解析为“未设置”，因此模板在填写前是合法的，下层也可继续提供该值。
- `endpoint`：可选的完整 chat-completions URL；优先于 `base_url`。未设置时 URL 为 `{base_url}/chat/completions`；`base_url` 上的 query string 会被保留（`https://host/v1?api-version=1` → `https://host/v1/chat/completions?api-version=1`）。
- `headers`：额外 HTTP 请求头（字符串值的内联表；名称必须是合法 HTTP token；值不能包含 CR/LF）。`Authorization` 和 `Content-Type` 由 gish 管理（`Bearer <api_key>` / `application/json`），用户值会被警告并忽略；`api_key` 仍为必填。
- `shell`：绝对/相对路径或 PATH 名称（支持 `bash`/`zsh`/`sh`/`dash`/`ksh`/`fish`/`ash`、`pwsh`、`powershell.exe`、`cmd.exe`）；未知/缺失在启动前以退出码 2 退出。探测与执行规则见 [shell.md](shell.md)；写回目标见上文“来源与分层”。
- `max_turns`：默认 `1024`；正整数 = 每次运行最大模型请求数（包含最终回答轮），达到上限退出 3；`0` = 无限。有限的默认值可以拦住失控循环，同时远高于正常任务的轮数。
- `max_tool_result_chars`：默认 `20000`；单条工具结果最多保留的字符数（中间截断，前后等长）；`0` 关闭截断。超过上限的完整输出仍会保存到临时文件（见 [shell.md](shell.md)）。
- `enable_tools`：默认 `true`。为 `false` 时请求省略 `tools`/`tool_choice`，模型只做纯文本回复，agent 循环一轮后结束；CLI `--tools` / `-nt/--no-tools` 可在单次运行中双向覆盖。
- `save_context`：默认 `true`（CLI：`--save`/`--no-save`）。设为 `false` 用于不想进入会话的临时一轮：运行把上下文文件一次性读入内存，之后从不写入（user 输入、assistant/tool 追加以及 `[repair]` 修复都留在内存中），因此下一次运行从不变的文件开始，模型也不会记住这一轮。配置侧的写回（api_key 混淆、自动探测的 shell 路径）仍然发生。输出格式与该开关无关。此模式下轮次之间不重新读取文件，因此运行期间模型通过 shell 对上下文文件的编辑不会被后续轮次看到；system 哈希检查自然通过。`--print-request`/`--dry-run` 本来就不写文件，因此该参数在那里没有效果。
- `obfuscate_api_key`：默认 `true`。为 `true` 时，明文 `api_key` 在请求前被混淆并写回提供该 key 的配置文件；已混淆的 key 无论开关如何都会解密使用。为 `false` 时不自动写回。见下文 “api_key 混淆”。
- `format`：`text`、`json` 或 `jsonl`；CLI `--format <text|json|jsonl>` 可双向覆盖。输出格式只改变 stdout 的序列化方式，从不影响上下文写回。
- `metadata`：仅 JSON；如果生效输出是 `text` 或 `jsonl` 且 metadata 启用（配置或 `--metadata-output`），gish 在启动前报错（退出 2）。
- `tools`：`off`（默认，不输出工具内容）、`call_only`（只输出工具调用命令）、`all`（命令 + 模型可见的工具结果）；没有只输出结果的模式。同时作用于纯文本、JSON 和 JSONL 输出；CLI `--tool-output <mode>` 可覆盖。
- `thinking`：是否在输出中包含模型 `reasoning_content`（CLI：`--thinking-output`/`--no-thinking-output`）；最终回复始终输出。流式时，推理增量先以暗色打印，再输出内容。
- `stream`：默认 `false`（CLI：`--stream`/`--no-stream`）。生效为 `true` 时，请求设置 `stream: true`，纯文本输出随 SSE 增量到达而打印（文本，以及开启 `thinking` 时的推理）。要求文本输出：生效为结构化输出（`--format json`/`jsonl` 或 `format = "json"`/`"jsonl"`）时流式是用法错误（退出 2）。流式不请求 `stream_options`/usage；工具调用缓冲到流结束，且只执行第一个工具调用；中断的流报告错误且从不追加部分 assistant 消息。忽略 `stream` 而返回 `application/json` 的厂商按普通非流式回复处理。注意事项见 [limitations.md](limitations.md)。
- `color`：`auto` 按流判断 TTY（非终端、`NO_COLOR` 非空或 `TERM=dumb` 时关闭）；`always` 强制着色（JSON stdout 除外）；`never` 关闭。配色细节见 [cli.md](cli.md#输出与诊断)。
- `[repair] invalid_lines` / `tool_pairing`：默认均为 `true`。对应开关关闭时，加载以退出码 1 失败（消息包含行号和 `repair.<name> is false`），文件保持原样，不发送 API 请求。忽略非首行 `system` 行不属于修复范围。完整修复表见 [context.md](context.md#上下文自动修复删除优先)。
- 解析器支持 `[provider]`/`[runtime]`/`[output]`/`[repair]`、`#` 注释、双引号字符串（`\"` `\\` `\n` `\t` 转义）、`true|false`、整数（透传允许负数）、浮点数、单行数组、单行内联表；旧表名 `[gish]` 不再识别。不支持的语法会带行号报错：单引号/多行字符串、日期、`nan`/`inf`、点号键、嵌套 section（如 `[provider.headers]`）、同一 section 内的重复键。没有 JSON `null`（TOML 本身也没有）。

## Provider 透传字段与请求头

`[provider]` 中 gish 不认识的任何键都会原样透传到**请求体顶层**。这使 gish 无需改代码即可适配厂商专属开关，例如 `thinking = { type = "enabled", clear_thinking = false }`（GLM/豆包/星火）、`enable_thinking = true`（千问/Kimi）、`reasoning_effort = "high"`、`max_tokens = 4096`、`temperature = 0.7`、`top_p = 0.95`、`stop = ["###"]`、`max_completion_tokens = 2048`、`stream_options = { include_usage = true }`。

请求体合并顺序（逐键，后者胜）：

1. 透传项（项目 `gish.toml` 逐键覆盖用户配置；嵌套对象整体替换，不做深度合并）；
2. gish 持有字段（`model`；`messages`；仅在 `enable_tools` 时的 `tools` + `tool_choice`；来自流式设置的 `stream`）。

唯一有类型的（非透传）`[provider]` 键是 `api_key`、`base_url`、`endpoint`、`model`、`headers`。用户若写入 gish 持有的键会**被警告并忽略**：`messages`、`tools`、`tool_choice`、`stream`（`model` 是有类型字段，不能作为透传键）。`stream_options` 会透传但带警告，因为 gish 通常发送非流式请求，部分厂商可能拒绝它（当本次运行启用流式时该警告被抑制）。

没有有类型的 `reasoning_effort`/`max_tokens`：它们是普通透传键，原样发送，不在 gish 侧校验（允许值见厂商文档）。仍然由 gish 管理、不能通过透传覆盖的是：`messages`、`tools`/`tool_choice`（硬编码的单一 `shell` 工具，不并行）、`stream`，以及 `Authorization`/`Content-Type` 请求头。

警告每次运行收集一次并打印到 stderr；发送前可用 `--print-request` 或 `--dry-run` 查看精确合并后的端点、打码头和请求体。未知透传键原样发送，因此拼写错误会被 gish 静默接受（厂商可能忽略它）——用 `--print-request`/`--dry-run` 检查请求，或用 `--thinking-output`/`--format json --metadata-output` 验证行为。

## 模型名称与厂商开关

gish 没有内置模型名或厂商默认值：必须配置 `model` 和 `base_url`。模型 ID 会变化——请使用官方文档或 `templates/providers/` 中的片段（每个文件都链接官方文档页面与验证日期）。`reasoning_effort`、`enable_thinking`、`thinking`、`max_tokens` 等是普通透传字段；存在时 gish 原样发送，不存在时省略（采用厂商默认）。厂商对取值的映射不同（例如 DeepSeek 将 `minimal→low`、`medium→high`、`ultra→max`）。

OpenAI 兼容厂商在 base URL 路径、模型名称、思考开关名称（`reasoning_effort` vs `enable_thinking` vs `thinking.type`）以及响应字段（例如豆包 `encrypted_content`，gish 会原样保留——见 [context.md](context.md)）上仍有差异。透传 + `headers` 可在不改代码的情况下处理这些差异。请从 `templates/providers/` 的片段开始，用 `--print-request` 验证，并查阅所链接的官方文档了解未列出的参数。

## 模板与初始化

配置不存在时，`gish --init` 生成模板（已存在则不覆盖并在 stderr 输出提示；`-f` 选择路径）：

- `[runtime]`、`[output]`、`[repair]` 显式列出所有 gish 默认值并带行尾说明（`shell` = 探测到的绝对路径，`max_turns=1024`，`max_tool_result_chars=20000`，`obfuscate_api_key=true`，`enable_tools=true`，`save_context=true`，`format="text"`，`metadata=false`，`tools="off"`，`thinking=false`，`stream=false`，`color="auto"`，`invalid_lines=true`，`tool_pairing=true`）；
- `[provider]` 只有三个必要字段，生效且为空（`api_key = ""`、`base_url = ""`、`model = ""`）；运行前填写（空值视为未配置，因此模板可以解析，但在设置 `base_url`/`model` 之前运行会退出 2）；
- 厂商专属可选字段不在 `--init` 模板中；请使用 `templates/providers/` 中的厂商片段（把 `[provider]` 块复制进 `gish.toml`，或运行 `gish -f templates/providers/<vendor>.toml`）。

## Shell 自动探测与写回

- 运行 agent 时若 `[runtime] shell` 为空：探测顺序为 Windows `pwsh` → `powershell.exe` → 系统目录 PowerShell；Unix `$SHELL` → PATH 中的 `bash`，解析出绝对路径（细节见 [shell.md](shell.md)）。
- 存在配置文件来源时，解析出的绝对路径会写回最高优先级的现有配置文件的 `[runtime] shell`（`--config` 文件 > 最近的 `gish.toml` > 已有用户配置），保留其余内容与注释；名称/相对路径会规范化为绝对路径；文件不可写时在 stderr 警告并继续。
- 后续运行跳过探测；工具描述中的 `Current shell: <absolute path> (<type>).` 保持稳定，不破坏缓存的提示前缀。

## api_key 混淆

默认（`[runtime] obfuscate_api_key = true`）情况下，当 `api_key` 仍是明文时，每次运行都会在请求前混淆它，并写回**提供该 key 的配置文件**（`--config` 文件、项目 `gish.toml` 或用户配置），只替换 `api_key` 行，保留其他设置、注释和行内注释。其他路径（`--init`、`--version`、`--print-request`、`--dry-run`、无待处理输入等）从不触碰 key。

- **存储格式**：`gish-enc:<salt>:<base64url(ciphertext)>`。`gish-enc:` 前缀标记需要解密的值；无前缀表示明文。`salt` 是混淆时的 Unix 纳秒时间戳（十进制，不保密）；`<base64url>` 是无填充密文。
- **算法**：`seed = SHA256(machine_id || salt)`；密钥流块为 `SHA256(seed || counter_be_u64)`，截取到明文长度并逐字节 XOR；`machine_id` 来自 `machine-uid` crate 读取的操作系统 machine ID。解密使用完全相同的过程。混淆后的 key 只能在创建它的机器上解密。
- **检测与错误**：以 `gish-enc:` 开头但格式非法的 `api_key` 会以退出码 2 退出（`malformed obfuscated api_key`），绝不当作明文处理；解密结果不是合法 UTF-8 时退出 2（`api_key cannot be decrypted on this machine (machine_id changed or config edited); replace it with the plaintext key`）。如果迁移/重装碰巧解出合法 UTF-8 乱码，则表现为 HTTP 401（退出 4）。
- **开关**：`obfuscate_api_key = false` 禁用写回（保持明文）；文件中已混淆的值仍会解密使用，且绝不转回明文。该开关无法跳过解密。
- **恢复/轮换**：把明文 key 放回配置；下次运行会按开关再次混淆。或者立即运行 `gish --obfuscate-key`（忽略 `obfuscate_api_key` 开关，不发送请求；已混淆的 key 会校验并保留）。如果只读的 `--config` 文件无法写入，gish 只在 stderr 警告，本次运行仍使用明文 key。
- **`machine_id` 不确定性**：运行时无法读取时，跳过写回并给出 stderr 警告（以明文运行）；显式 `--obfuscate-key` 在无法读取 `machine_id` 或无法解密已混淆 key 时以退出码 2 退出。
- **威胁模型**：只防止通过肩窥、截图、误提交或粘贴造成明文泄露，并把 key 绑定到本机；**不是加密**——同一台机器上任何能读取 `machine_id` 的人都可以还原明文。
