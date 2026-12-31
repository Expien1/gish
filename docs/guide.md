# gish 使用指南

面向使用者的完整操作教程：覆盖 gish 的全部命令与参数、输入来源、初始化、配置、上下文文件、shell 工具、输出模式与退出码。精确契约参考 [cli.md](cli.md)、[config.md](config.md)、[context.md](context.md)、[shell.md](shell.md)、[json.md](json.md)。

## 1. 心智模型

gish 是一次性命令，不是常驻聊天程序：

```text
gish.jsonl ──► 读取整个文件作为对话历史
               ├─ 追加本次 user 消息（可选）
               ├─ 请求模型；模型可调用唯一工具 shell
               ├─ 把 assistant 与 tool 消息追加回 gish.jsonl
               └─ 打印用户请求的输出后退出
```

- 唯一持久状态是上下文 JSONL 文件（默认 `gish.jsonl`，`-c/--context` 可换路径）；一个上下文文件相当于一个 session/agent，可随时编辑、删行、备份，无隐藏状态。
- 模型只有 `shell` 工具，工具定义硬编码在程序中，修改 JSONL 无法改变模型能力边界。
- stdout 只输出用户选择的内容，stderr 输出所有诊断。

## 2. 安装

- crates.io：`cargo install gish-agent`（包名 `gish-agent`，可执行文件名为 `gish`）。
- GitHub Releases：下载对应平台压缩包，解压后把 `gish`（Windows 为 `gish.exe`）加入 `PATH`。
- 源码：`cargo build --release` 生成 `target/release/gish`（Windows 为 `gish.exe`）。
- 检查：`gish --version` 或 `gish -v`，输出 `gish <版本>`。

## 3. 命令行用法总览

```text
gish [OPTIONS] [MESSAGE...]
gish --init [OPTIONS] [PROMPT...]
gish --obfuscate-key [OPTIONS]
gish --version
gish --help
```

### 3.1 参数

| 参数 | 简写 | 用途 |
|---|---|---|
| `--context <path>` | `-c` | 上下文 JSONL 路径（默认 `gish.jsonl`） |
| `--config <path>` | `-f` | 指定 TOML 配置文件；只用内置默认值 + 该文件，不再查找默认配置 |
| `--input <value>` | 无 | 一条输入：已存在文件路径读全文，否则按字面文本 |
| `--init` | `-i` | 生成上下文与配置模板并退出；可用位置参数或 stdin 提供 system 提示词 |
| `--obfuscate-key` | 无 | 仅把配置中的明文 `api_key` 混淆写回来源文件并退出 |
| `--version` | `-v` | 打印版本号并退出 |
| `--json` | `-j` | 输出格式设为 JSON（等价 `[output] format = "json"`） |
| `--show-tools <mode>` | 无 | `off`（默认）/`call_only`/`all`；覆盖 `[output] tools` |
| `--show-thinking` | 无 | 输出包含模型 `reasoning_content` |
| `--show-metadata` | 无 | 仅 JSON 有效：输出汇总 `usage`；纯文本下退出 2 |
| `--no-tools` | `-nt` | 关闭 shell 工具，退化为纯文本聊天；覆盖 `[runtime] enable_tools` |
| `--color <mode>` | 无 | `auto`（默认）/`always`/`never` |
| `--help` | `-h` | 打印帮助并退出 |
| `MESSAGE...` | — | 位置输入，与 `--input` 语义相同；与 `--init` 同用时为 system 提示词文本或文件 |

选项可写在消息之前或之后；消息以 `-` 开头时用 `--` 结束选项解析。

### 3.2 动作参数与冲突

以下参数是互斥的动作模式，冲突时退出 2 且不创建/修改文件：

- **`--json`** 不能与 `--init`、`--version`、`--obfuscate-key` 同用。
- **`--init`** 不能与 `--input`、`--json`、`--version`、`--obfuscate-key`、`--show-tools`、`--show-thinking`、`--show-metadata`、`--no-tools` 同用；允许 `-c`、`-f`、`--color`、位置参数与 stdin。
- **`--obfuscate-key`** 不能与 `--init`、`--version`、`--input`、`--json`、`--show-*`、`--no-tools`、位置参数同用；允许 `-f`、`-c`、`--color`。
- **`--version`** 与 `--init`/`--obfuscate-key`/`--json` 冲突（其它运行时参数被忽略，因为直接打印版本退出）。

错误信息统一为 `gish: <option> cannot be combined with --<action>` 或 `--json cannot be combined with --init, --version, or --obfuscate-key`。

## 4. 初始化：`--init`

`gish --init` 创建上下文文件（默认 `gish.jsonl`，`-c` 可改）和配置模板（默认 `gish.toml`，`-f` 可改），stdout 为空，stderr 打印创建结果与下一步提示：

- 上下文已存在：退出 2，不覆盖。
- 配置模板已存在：保留原文件并给出黄色警告，退出 0，继续完成初始化提示。
- system 提示词来源（与普通输入规则一致，三选一）：
  1. 位置参数：`gish --init prompt.txt` 读取已存在文件的全文（去掉开头 UTF-8 BOM）；`gish --init "You are ..."` 多个参数以空格连接作为字面文本；路径不存在时按字面文本处理。
  2. 管道 stdin：`echo "You are ..." | gish --init`（空 stdin 不算输入）。
  3. 都未提供：使用内置工具无关的极简默认提示词。
- 位置参数与 stdin 同时提供：退出 2，不创建文件。
- 生成的上下文只有一行 system 消息，用户可自由编辑；生成的配置模板显式写出 `[runtime]`/`[output]`/`[repair]` 全部默认值，`[provider]` 字段默认注释（含 `# api_key` 占位），并填入自动探测到的绝对 shell 路径。

## 5. 输入方式（运行任务）

### 5.1 三种来源（三选一）

1. **位置参数 `MESSAGE...`**：多个参数先以空格连接；结果是已存在文件路径则读取文件全文，否则按字面文本。
2. **`--input <value>`**：规则同位置参数，不含简写。`gish --input "hi"` 与 `gish "hi"` 等价。
3. **管道/重定向 stdin**：当 stdin 不是终端时读取全部内容；空 stdin 不算输入。

同时提供多种来源（如位置参数 + stdin、`--input` + 位置参数）报错退出 2，不合并、不猜测。

### 5.2 追加语义与待处理输入

- 识别到的输入包装为 `{"role":"user","content":"..."}` **追加**到上下文文件末尾（不是替换），然后运行。
- 三种来源都没有时：若 JSONL 最后一条是 `role: "user"`，则把它当作待处理输入运行；否则 stderr 输出 `gish: no pending user input...` 并以退出 0 结束（纯文本 stdout 为空；JSON 模式输出 `{"messages":[]}`，开启 metadata 时为 `{"messages":[],"usage":null}`）。这种情况不要求配置 `api_key`。
- 若想发送的字面文本恰好等于当前目录某个文件名，请改用管道 stdin 或手动追加 JSONL 行。

## 6. 配置与 API Key

完整字段、模板与规则见 [config.md](config.md)。

### 6.1 查找与层级

- 给出 `-f/--config <path>`：使用内置默认值 + 该文件；文件必须存在且合法，不再读取默认配置。
- 未给出 `-f` 时，从低到高叠加：内置默认值 → 用户级 `$XDG_CONFIG_HOME/gish/config.toml`（否则 `~/.config/gish/config.toml`，Windows 回退 `%USERPROFILE%\.config\gish\config.toml`）→ 项目级 `gish.toml`（从 cwd 向上查找，到包含 `.git` 的目录为止或文件系统根）。字段逐级覆盖；缺失文件静默忽略。
- 未知 section/key、非法值均退出 2；旧 `.gish.toml` 不再识别。

### 6.2 四个配置表

```toml
[provider]
api_key = "sk-..."          # 必填；缺失/空 -> 退出 2；可存储为 gish-enc:...
base_url = "https://api.deepseek.com"
model = "deepseek-flash"    # 或 deepseek-v4-pro
reasoning_effort = "high"   # 可选：minimal|low|medium|high|xhigh|max|ultra；不填不传
max_tokens = 4096           # 可选：正整数；不填不传

[runtime]
shell = "C:\\...\\powershell.exe"  # 可选：路径或 PATH 名称；不填自动探测并写回
max_turns = 0               # 0/省略 = 无限；正整数 = 单次运行最大请求轮数
obfuscate_api_key = true    # 明文 api_key 是否自动混淆写回
enable_tools = true         # false = 不发 tools、不执行工具（纯文本聊天）

[output]
format = "text"             # text | json
metadata = false            # 仅 JSON：输出汇总 usage
tools = "off"               # off | call_only | all
thinking = false            # 输出 reasoning_content
color = "auto"              # auto | always | never

[repair]
invalid_lines = true        # 删除首行后的非法 JSON 行并写回
tool_pairing = true         # 删除不配对的 tool / tool_calls 并写回
```

- `shell`：可填绝对/相对路径或 PATH 名称，支持 bash/zsh/sh/dash/ksh/fish/ash（`-c`）、pwsh、powershell（5.1 UTF-8 兼容层）、cmd；未知/不存在退出 2。有配置文件来源时，解析出的绝对路径写回当前生效配置文件的 `[runtime] shell`（保留其他行与注释，只改该行），之后不再探测；工具 description 显示 `Current shell: <路径> (<类型>).`。
- `max_turns`：达到正整数上限后不再请求，退出 3（见第 9 节）。
- `enable_tools = false` 等价于 `-nt/--no-tools`（仅对当次运行覆盖为 false）。
- `[output]` 字段与 CLI 合并：`-j` 强制 json；`--show-tools` 显式给出时覆盖配置；`--show-thinking`、`--show-metadata` 与配置 bool 逻辑或。
- 模型名称与 `reasoning_effort` 映射：默认 `deepseek-flash`；`deepseek-v4-pro` 可配；旧别名 `deepseek-v4-flash` 等已退役但仍接受。`minimal→low`、`low→low`、`medium→high`、`high→high`、`xhigh→high`、`max→max`、`ultra→max`；不填则不传，用厂商默认。
- 不进入配置的常量：`DEFAULT_TIMEOUT_S=600`、`MAX_TIMEOUT_S=3600`、`OUTPUT_MAX_CHARS=100_000`、HTTP 请求全局超时 600s、工具 schema。不支持的字段：`temperature`/`top_p`/`penalties`（思考模式不生效）、`thinking`（非本协议）。

### 6.3 API Key 与混淆

- `api_key` 只从配置文件读取：不读环境变量（`DEEPSEEK_API_KEY` 被忽略），不提供 `--api-key`，不写入 stdout/JSONL/日志；缺失时退出 2 且不发起请求。
- 明文 key 且 `[runtime] obfuscate_api_key = true` 时：发起请求前混淆并写回**提供该 key 的配置文件**（只替换 `api_key` 行并保留行内注释，其它行不变），本次仍使用明文。前缀格式 `gish-enc:<salt>:<base64url>`：`salt` 为 Unix 纳秒时间戳，`seed = SHA256(machine_id || salt)`，密钥流逐块 `SHA256(seed || counter_be_u64)` 截断到明文等长后 XOR；`machine_id` 由 `machine-uid` 读取。
- 带 `gish-enc:` 前缀的值总是先解密再使用（即使开关为 false，也不会改回明文）；前缀格式非法或解密失败退出 2。
- 已混淆 key 只能在生成它的同一台机器上解密；换机/重装后需重填明文（`obfuscate_api_key = false` 只关闭自动写回，不能解密已有密文）。同理若解出有效 UTF-8 乱码，可能表现为 API 返回 401（退出 4）。这是防肩窥/误提交的混淆，**不是加密**。
- 运行时读不到 `machine_id`：放弃写回并黄色警告，仍用明文运行；显式 `--obfuscate-key` 则退出 2。
- 手动动作：`gish --obfuscate-key` 读取解析后的配置，若 key 为明文则混淆并写回后退出 0（忽略 `obfuscate_api_key=false`）；若已混淆则校验本机可解密并保持不变、退出 0；缺 key 或解密失败退出 2；写回失败退出 1。
- 写回失败（只读文件等）只 stderr 警告并继续本次运行（显式 `--obfuscate-key` 写回失败除外，退出 1）。

## 7. 上下文 JSONL 规范与编辑

完整格式与修复规则见 [context.md](context.md)。

### 7.1 文件结构

- 第 1 行必须是 `role: "system"` 的 JSON 对象；`--init` 写入工具无关的极简默认提示词，用户可自由替换/编辑。
- 第 2..N 行为按时间顺序的 `user` / `assistant` / `tool` 消息，gish 按行序原样作为请求的 `messages` 数组。
- 非第一行出现 `role: "system"` 时忽略该行并 stderr 警告（不删文件行）；空行忽略。
- 消息字段：`user` 需 `content`；assistant 纯文本含 `content` 与可选 `reasoning_content`；assistant 工具调用为 `content: null` + `tool_calls`（每项含 `id`、`type: "function"`、`function.name`、`function.arguments` 字符串）+ 可选 `reasoning_content`；`tool` 需 `tool_call_id` 与 `content`（shell 合并输出 + 状态行）。
- 模型返回的 `reasoning_content` 必须保存并在后续请求原样回传（DeepSeek 带 `tools` 请求的硬性要求，缺失可能 HTTP 400）；序列化时 `reasoning_content` 缺失则省略字段，`content` 始终存在（工具调用时为 `null`）。

### 7.2 手工管理与续聊

- 继续对话：用同一上下文再运行并给新输入；或手动追加 `{"role":"user","content":"..."}` 后直接运行（末尾待处理 user）。
- 删除失败轮次：删掉一组 `assistant(tool_calls)` + 对应 `tool`（建议整对删除）后即可继续任务；只删一半会被自动修复（或关闭修复时报错）。
- 修改 system：第一行是什么就是什么；运行期间 system 被改（例如模型通过 shell 修改）会在结束时 stderr 警告 `gish: system message was modified during this run; review the context file`，不还原、不阻止，下一次运行使用修改后的 system。
- 用 git 管理上下文文件、脚本批量编辑等都可以（文件不存在时不会自动创建，需先 `--init` 或手动创建）。

### 7.3 自动修复（`[repair]`）

加载时（运行开始及循环内每轮重载）默认执行确定性修复并**原子写回**，stderr 逐条警告：

| 情况 | 默认处理（开关为 true） |
|---|---|
| 首行缺失/非法/不是 system | 报错退出 1，不修改文件 |
| 首行之后的非法 JSON / 无法解析的行 | 删除该行并写回，警告 `line N: removed invalid JSON line (...)` |
| 孤儿 `tool` 消息（前面没有匹配 id 的 assistant `tool_calls`） | 删除该 tool 行，警告 `line N: dropped orphan tool message (...)` |
| assistant 的 `tool_call` 缺少对应 `tool` 响应 | 删除该 tool_call（assistant 因此无 tool_calls 时有文本保留为纯文本，否则删整行），警告 |
| 多个 `tool_calls` 部分匹配 | 保留匹配成功的调用与 tool 消息，删除其余 |
| 未知 `role` 等不确定项 | 不修复、不删除，原样交 API 决定（API 拒绝则退出 4） |
| 配对完整/正常行 | 不改动（保留原始行文本与格式） |

- `invalid_lines = false`：首行后的非法 JSON 行不删除，改为带行号报错退出 1，不修改文件、不请求 API。
- `tool_pairing = false`：任何配对问题都不删除，改为列出所有问题行报错退出 1，不修改文件、不请求 API。
- 非第一行 system 的忽略警告不属于修复开关；修复是幂等的。

## 8. Shell 工具与运行循环

完整契约见 [shell.md](shell.md)。

### 8.1 工具参数与行为

- 唯一工具 `shell`：`command`（必填字符串）+ 可选 `timeout_s`（秒，1..=3600；默认 600）。越界（<1、>3600、非有限数）拒绝执行，tool result 返回 `gish: timeout_s must be between 1 and 3600 seconds, got {value}; command not run`。
- 每次执行独立进程：cwd 继承 gish 的 cwd（`cd` 不持久化）、环境变量继承、stdin 指向空设备；stdout 与 stderr 合并。
- 超时杀死整棵进程树：Unix 进程组 `kill -KILL -pgid`；Windows `taskkill /T /F /PID`。
- 非零退出码是正常结果（模型在末尾状态行看到 `[exit: N, T.Ts]`）；仅参数校验失败或 spawn 失败返回错误 tool result（`gish: <原因>\n[exit: -1]`）。
- 输出超过 100,000 字符时中间截断为前 50,000 + `\n[gish: output truncated, middle omitted]\n` + 后 50,000；完整输出写入系统临时目录 `gish-output-<pid>-<nanos>.txt`，路径附在 tool result 末尾（临时文件不自动清理）。
- tool result 内容格式：

```text
<合并后的 stdout+stderr 输出>
[full output: <临时文件路径>]  # 仅截断时
[exit: <code|none>, <秒>s]     # 正常结束，最后一行
[timeout: killed after <N>s]   # 超时，替代状态行
```

不加 `exit_code:`/`stdout:` 标题行；输出为空时只有状态行。工具级错误统一为 `gish: <原因>\n[exit: -1]`。

### 8.2 Shell 解析

- 支持：bash/zsh/sh/dash/ksh/fish/ash（`<shell> -c <command>`）、pwsh（`-NoLogo -NoProfile -NonInteractive -Command`）、PowerShell 5.1（同参数 + UTF-8/退出码兼容层，命令经 `GISH_SHELL_COMMAND` + `Invoke-Expression`）、cmd.exe（`/D /C`）。
- 未配置 `[runtime] shell` 时自动探测：Unix `$SHELL`（无效则 PATH `bash`）；Windows `pwsh` → `powershell.exe` → 系统目录 PowerShell。
- 未知或不存在的 shell 在启动前退出 2；解析结果写回当前生效配置文件（存在配置文件来源时）。

### 8.3 循环行为

- 每轮从磁盘重新加载 JSONL，调用 `POST {base_url}/chat/completions`：携带 `tools=[shell]`、`tool_choice="auto"`、`stream: false`，以及配置中的 `reasoning_effort`、`max_tokens`；不传 `temperature`/penalties/`thinking`。
- 纯文本回复：追加 `{"role":"assistant","content":...,"reasoning_content":...}` 后结束。
- 工具调用：`tool_calls` 只取第一个执行（多于一个时 stderr 警告 `only the first is executed`）；函数 arguments 不是合法 JSON 或缺 `command` 时回注 `gish: invalid tool arguments\n[exit: -1]` 并继续循环。
- 工具禁用（`-nt/--no-tools` 或 `enable_tools=false`）：请求省略 `tools`/`tool_choice`，循环一轮结束；若服务端仍返回 `tool_calls`，stderr 警告并忽略；若上下文含旧 `tool`/`tool_calls` 消息，启动时警告（不改文件，部分服务端可能拒绝）。
- `max_turns`（默认 0=无限）：达到正整数上限时不再请求，stderr 输出最后 tool result 前 500 字符摘要与 `gish: MAX_TURNS reached without final answer`，退出 3；最后一条 tool result 已保留在 JSONL 中；JSON 模式输出已收集的 messages/usage，不追加最终 assistant 文本。
- 结束时重新加载首行 system 比较哈希，不一致仅警告。

## 9. 输出与退出码

### 9.1 stdout / stderr 规则

- stdout 只输出用户选择的内容：默认是模型最终回答（纯文本）；启用 `--show-tools`/`--show-thinking` 时按事件顺序实时追加工具命令/模型可见工具结果/reasoning。
- stderr 输出所有诊断：错误、警告、修复通知、状态提示；JSON 模式下错误也只写 stderr，stdout 保持为空。
- 纯文本输出不包含 metadata；`--show-metadata` 仅能与 JSON 输出一起使用（否则退出 2：`gish: --show-metadata requires JSON output (--json or [output] format = "json")`）。

### 9.2 纯文本输出控制

- 默认只输出最终回答；`--show-thinking` 输出 `reasoning_content`（暗色）。
- `--show-tools off`（默认）不输出工具信息；`call_only` 输出工具调用命令（青色，参数解析失败时输出原始 arguments）；`all` 额外输出模型可见的工具结果（暗色，含状态行/截断标记）。
- 这些开关只影响输出，不影响 shell 执行或 JSONL 持久化；`reasoning_content` 无论是否显示都保存并回传。

### 9.3 JSON 输出

`-j/--json` 或 `[output] format = "json"` 时，正常结束（最终回答或达到 `max_turns`）输出单个紧凑 JSON 对象：

```json
{"messages":[{"role":"assistant","content":"最终回答"}],"usage":{"prompt_tokens":100,"completion_tokens":10,"prompt_cache_hit_tokens":60,"prompt_cache_miss_tokens":40}}
```

- `messages` 只包含**本次运行模型生成的消息**（不包含 system/user/历史上下文），每条为 OpenAI 原生 message 对象：最终 assistant 始终包含（`--show-thinking` 时带 `reasoning_content`）；`tools = "call_only"` 额外包含带 `tool_calls` 的 assistant 消息；`tools = "all"` 再额外包含对应 `tool` 消息（内容为模型可见的截断版结果）；多个 `tool_calls` 只记录实际执行的第一个。
- `usage` 仅在 `--show-metadata` 或 `[output] metadata = true` 时出现；汇总所有已返回 usage 的轮次：`prompt_tokens`、`completion_tokens`、`prompt_cache_hit_tokens`、`prompt_cache_miss_tokens`（OpenAI 嵌套 `cached_tokens` 映射为 hit，miss 由总 prompt - hit 推算）；从未收到 usage 时为 `null`，某字段从未出现则省略该键。
- 无待处理输入时输出 `{"messages":[]}`（开启 metadata 时 `{"messages":[],"usage":null}`）。
- stdout 的 JSON 永不含 ANSI 颜色；错误时不输出 JSON，仅 stderr。

### 9.4 颜色

- `color = "auto"`（默认）：仅当对应流是终端时着色（重定向/管道自动无色；`NO_COLOR` 非空或 `TERM=dumb` 时关闭）；`always` 强制；`never` 关闭；JSON stdout 永不着色；参数解析错误也遵守 `--color`。
- stdout 按内容类型：最终回答默认色；reasoning 与工具结果暗色；工具调用（含原始 arguments）青色。
- stderr 按诊断级别：错误红色（非零退出）、警告黄色（可继续/降级，`max_turns` 警告退出 3）、通知/状态默认色（`created ...`、`obfuscated api_key ...`、`no pending user input...` 等）、次要提示/细节暗色（`Try 'gish --help' for usage.`、`last tool result: ...`）。
- 工具执行失败属于暗色的模型可见 tool 结果（`gish: ...` + `[exit: -1]`），不是 stderr 错误。

### 9.5 退出码

| 码 | 含义 |
|---|---|
| 0 | 成功：最终文本、`--init`、`--obfuscate-key`、`--version`、`--help`、无待处理输入 |
| 1 | 运行时错误：I/O、JSONL 解析失败/关闭修复时的修复报错、provider 解析/传输失败、显式 `--obfuscate-key` 写回失败 |
| 2 | 配置/使用错误：缺 `api_key`、配置缺失/非法、上下文文件不存在、多输入来源、动作参数冲突/多个提示词来源、`--init` 目标上下文已存在、`--show-metadata` 配纯文本、`--json` 冲突、无效 `api_key` 混淆串或解密失败 |
| 3 | 配置了正整数 `max_turns` 并达到上限仍未得到最终文本（默认无限不触发） |
| 4 | Provider 返回 HTTP 非 2xx（stderr 含状态码与响应体前 500 字符） |

任何未列出的配置/输入错误信息与示例见 [cli.md](cli.md#错误信息要点)。

## 10. 多 agent 与递归

- **并行**：每个 agent 使用独立的上下文文件与独立工作目录（各自读取自己的 `gish.toml` 或用 `-f`）。不要共享同一上下文文件：没有文件锁，并发追加结果不可靠。
- **递归**：模型可通过 shell 直接运行 gish 派发子 agent；子进程读取其工作目录向上找到的 `gish.toml`（或命令中 `-f`）。支持多级递归，但没有递归深度或 token 预算限制，每层都增加请求和费用，需要在 prompt 中限定子任务范围。
- **组合**：由于状态是纯文本 JSONL 且输出是纯文本，可用 git 管理多分支对话、用 shell 脚本串联多个 agent、把 stdout 管道给其他工具。

## 11. 安全边界、验证与更多文档

- 模型可执行任意 shell 命令（包括修改上下文文件）；system 哈希检查只警告，不阻止、不还原；上下文会全部发给配置的 API；`gish.toml` 含密钥请加入 `.gitignore` 并限制权限。
- 当前不支持流式输出、并行工具调用、自动上下文压缩、沙箱/审批、session 恢复、TUI；完整清单见 [limitations.md](limitations.md)。
- 测试与检查命令见 [testing.md](testing.md)；设计取舍见 [design-notes.md](design-notes.md)；发布见 [publishing.md](publishing.md)。
