# gish 使用指南

面向使用者的操作说明。需求与边界见 [SPEC.md](SPEC.md)；精确契约见 [cli.md](cli.md)、[config.md](config.md)、[context.md](context.md)、[shell.md](shell.md)。

## 1. 心智模型

gish 是一次性命令，不是常驻聊天程序：

```text
gish.jsonl ──► 读取整个文件作为对话历史
               ├─ 追加本次 user 消息（可选）
               ├─ 请求模型；模型可调用唯一工具 shell
               ├─ 把 assistant 与 tool 消息追加回 gish.jsonl
               └─ 打印模型最终文本到 stdout 后退出
```

- 唯一持久状态是上下文 JSONL（默认 `gish.jsonl`，`-c/--context` 可换路径），可随时编辑、删行、备份；没有 session 数据库或隐藏状态。
- 每次运行就是“继续这段对话”。模型只有 `shell` 工具，工具定义硬编码在程序中，修改 JSONL 无法改变模型能力边界。

## 2. 安装

需要 Rust 工具链（edition 2024+）。`cargo build --release` 后把 `target/release/gish`（Windows 为 `target\release\gish.exe`）所在目录加入 `PATH`。检查：`gish --version`。构建度量见 [README](../README.md#构建与度量)。

## 3. 配置与 API Key

API key 写在 TOML 配置里，不读取环境变量。最小 `gish.toml`：

```toml
[provider]
api_key = "sk-你的key"
base_url = "https://api.deepseek.com"
model = "deepseek-flash"

[runtime]
shell = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"  # 可选；不填自动探测
max_turns = 0               # 0 = 无限（默认）
enable_tools = true         # false = 纯文本聊天

[output]
format = "text"             # text | json
tools = "off"               # off | call_only | all
```

字段说明、模板、混淆与逐级覆盖规则见 [config.md](config.md)。

- 未给 `-f/--config` 时按“内置默认值 → 用户配置 → 最近的项目 `gish.toml`（向上到 git 根）”叠加；`-f` 只用内置默认值 + 指定文件。想换模型就准备多个配置文件：`gish -f pro.toml "任务"`。
- 配置里缺 `api_key`（或为空）时在发请求前以退出码 2 退出（无待处理输入时直接退出 0，不要求 key）。
- 明文 `api_key` 首次运行默认会混淆写回为 `gish-enc:...`（绑定当前机器，`[runtime] obfuscate_api_key = false` 可关闭）；换机后需重填明文 key。也可用 `gish --obfuscate-key` 只执行混淆立即返回。见 [config.md](config.md#api_key-混淆)。
- 配置含密钥：加入 `.gitignore`，不要提交。
- `gish --init` 生成配置模板（已存在不覆盖）：`[runtime]`、`[output]`、`[repair]` 显式写默认值，`[provider]` 注释留白供手动填写。

## 4. 第一次运行

```bash
# 1. 初始化上下文与配置模板（不覆盖已有文件）
gish --init
gish --init -c work.jsonl -f my.toml    # 自定义路径
gish --init prompt.txt                  # system 提示词：已存在文件读全文
gish --init "You are ..."               # system 提示词：字面文本
echo "You are ..." | gish --init        # system 提示词：stdin

# 2. 发起任务（输入方式任选其一）
gish "列出当前目录的 .rs 文件并总结"
gish --input "解释这个仓库"
gish prompt.txt
echo "解释 src/main.rs" | gish
```

选项可写在消息前或后；消息以 `-` 开头时用 `--` 结束选项解析。默认 stdout 只有模型最终回答，可直接接管道：`gish "总结这个仓库" > answer.txt`。

`--init` 是配置阶段，不能与 `--input`、`--json`、`--version`、`--obfuscate-key`、`--show-*`、`--no-tools` 同用（退出 2）；system 提示词位置参数与 stdin 只能二选一。

## 5. 日常使用

### 5.1 继续对话

用同一上下文再执行并给新输入即可：gish 加载全部历史、追加 user 行、继续调用工具直到最终文本。`gish "继续上一步"` / `gish -c work.jsonl "继续上一步"`。

### 5.2 输入来源

| 途径 | 用法 | 说明 |
|---|---|---|
| 位置参数 | `gish "做 X"` / `gish prompt.txt` | 若恰好是**已存在文件路径**则读全文，否则按字面文本；多个参数先以空格连接 |
| `--input` | `gish --input "做 X"` / `gish --input prompt.txt` | 与位置参数语义相同 |
| 管道/重定向 | `cat task.txt \| gish` | stdin 非终端且非空时读取全文 |
| 末尾待处理 user | 手动追加 `{"role":"user","content":"..."}` 后运行 `gish` | 无其他输入且最后一条是 user 时自动继续；否则退出 0 并提示 |

一次运行只接受一种来源，多种同用退出 2。识别到的输入包装为 user 消息**追加**到文件末尾。若想发送的字面文本恰好是现有文件名，改用管道或手动追加 JSONL。

### 5.3 关闭工具（纯文本聊天）

`gish -nt "只回答问题"` 或 `--no-tools`（等价配置 `[runtime] enable_tools = false`）：请求不携带 `tools`，不执行命令，一轮返回纯文本。与只控制显示的 `--show-tools` 不同。若上下文含旧工具消息会给出警告；异常返回的 `tool_calls` 会被忽略并警告。

### 5.4 常用简写

`-c/--context`、`-f/--config`、`-i/--init`、`-j/--json`、`-nt/--no-tools`、`-v/--version`、`-h/--help`。完整参数见 [cli.md](cli.md)。

## 6. 编辑上下文 JSONL

每行一个 JSON 对象：

```json
{"role":"system","content":"You are gish, a terminal assistant. ..."}
{"role":"user","content":"列出 .rs 文件"}
{"role":"assistant","content":null,"reasoning_content":"...","tool_calls":[{"id":"call_1","type":"function","function":{"name":"shell","arguments":"{\"command\":\"ls *.rs\"}"}}]}
{"role":"tool","tool_call_id":"call_1","content":"exit_code: 0\nstdout:\ndemo.rs\n[exit 0, 0.2s]"}
{"role":"assistant","content":"当前目录有一个 demo.rs。","reasoning_content":"..."}
```

- 可删除失败轮次（整组 assistant `tool_calls` + 对应 `tool`）；删除不完整时 gish 默认自动删除缺失的另一半并原子写回、stderr 逐条警告；`[repair] tool_pairing = false` 可关闭修复改为报错退出 1。
- 首行后的非法 JSON 行默认删除并写回；`[repair] invalid_lines = false` 时改为报错退出 1。非首行 `system` 忽略并警告；未知 `role` 不删、交 API 报错；空行忽略。
- 首行是什么 system 就是什么。运行期间 system 被改会在结束时警告，不还原、不阻止。
- 格式、字段与修复规则见 [context.md](context.md)。

## 7. Shell 工具行为

每次调用独立进程，工作目录继承 gish 的 cwd（`cd` 不持久化），stdin 指向空设备，stdout+stderr 合并返回；非零退出码是正常结果。默认超时 600 秒，`timeout_s` 取值 1–3600，超时杀整棵进程树；超过 100,000 字符中间截断并把完整输出存临时文件。Unix 用 `$SHELL`/`bash`，Windows 优先 `pwsh` 否则 `powershell.exe`；PowerShell 5.1 强制 UTF-8 输出。详见 [shell.md](shell.md)。

## 8. 输出与过程观察

stdout 只输出用户选择的内容，stderr 只输出诊断（警告、修复通知、错误）；输出开关只影响显示，不影响执行与 JSONL：

- 纯文本（默认）：最终回答；`--show-thinking` 加 reasoning；`--show-tools call_only|all` 加工具命令 / 工具命令 + 模型可见结果（实时输出、无自造装饰）。`--show-metadata` 仅 JSON 有效。
- JSON（`-j/--json` 或 `[output] format = "json"`）：结束时输出单个对象 `{"messages":[...],"usage":...?}`；`messages` 只含本次运行模型生成的消息，按 tools/thinking 过滤；`--show-metadata` 才含汇总 `usage`。结构见 [json.md](json.md)。
- 颜色：`--color auto`（默认，仅终端着色；`NO_COLOR`/`TERM=dumb` 关闭）、`always`、`never`；JSON stdout 永不着色。stdout 按内容着色（最终回答/工具结果默认色、reasoning 暗色、工具调用青色）；stderr 按级别着色（错误红 → 警告黄 → 通知默认色 → 次要提示暗色，均含退出码边界说明）。详见 [cli.md](cli.md#输出与诊断)。
- `reasoning_content` 无论是否显示都保存并回传上下文。

## 9. 退出码与排错

| 码 | 含义 |
|---|---|
| 0 | 成功 / `--init` / `--version` / 无待处理输入 |
| 1 | 运行时错误（I/O、JSONL 解析或修复关闭报错、provider 解析/传输失败） |
| 2 | 配置/使用错误（缺 `api_key`、配置缺失/非法、上下文不存在、多输入来源、动作参数与运行参数冲突、`--init` 目标已存在或多个提示词来源、`--show-metadata` 配纯文本、`--json` 冲突等） |
| 3 | 配置了正整数 `max_turns` 并达到上限仍无最终文本（默认无限不触发） |
| 4 | Provider 返回 HTTP 非 2xx（stderr 有状态码与响应体前 500 字符） |

常见现象：无输出退出 0 见 stderr `no pending user input...`；缺 key 见 `api_key not set in config`；HTTP 400 可查看 stderr 的修复警告或手工检查配对。完整错误信息见 [cli.md](cli.md#错误信息要点)。

## 10. 多 agent 与递归派发

- **并行**：每个 agent 用独立的上下文文件和工作目录（各自读取自己的 `gish.toml` 或用 `-f`）。不要共享同一上下文文件：无文件锁，并发结果不可靠。
- **递归**：模型可通过 shell 直接运行 gish 派发子 agent；子进程读取其目录向上找到的 `gish.toml`（或命令中 `-f`）。实测两级递归可用，但没有递归深度或预算限制，需在 prompt 中明确子任务边界。实测数据见 [experiments.md](experiments.md)。

## 11. 安全边界与限制

- 模型可执行任意 shell 命令（包括修改上下文文件）；system 哈希检查只警告，不阻止、不还原。请只在信任的环境使用。
- 上下文历史会全部发送给 API，不要放入不希望外传的敏感信息。`gish.toml` 注意权限与版本控制。
- 不做流式输出、并行工具调用（多个 `tool_calls` 只执行第一个并警告）、沙箱/审批流、session 恢复。完整限制见 [README](../README.md#已知风险与边界)。

## 12. 验证

```bash
cargo test                    # 不消耗 API 配额
GISH_INTEGRATION=1 DEEPSEEK_API_KEY=... cargo test --test integration -- --nocapture   # 真实 API 闭环
```

覆盖范围见 [testing.md](testing.md)。
