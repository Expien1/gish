# gish 使用指南

面向使用者的完整操作说明。需求与边界见 [SPEC.md](SPEC.md)；各主题的精确契约见 [cli.md](cli.md)、[config.md](config.md)、[context.md](context.md)、[shell.md](shell.md)。

## 1. 心智模型

gish 不是常驻聊天程序，而是一次性命令：

```text
context.jsonl  ──►  gish 读取整个文件作为对话历史
                      │
                      ├─ 追加你这次提供的 user 消息（可选）
                      ├─ 请求模型；模型可调用唯一工具 shell
                      ├─ 把 assistant 消息与 tool 结果追加回 context.jsonl
                      └─ 把模型最终文本打印到 stdout 后退出
```

- 持久状态只有 `context.jsonl` 一个文件，你随时可以打开编辑、删行、备份。
- 每次运行就是"继续这段对话"；没有 session 数据库、没有隐藏状态。
- 模型只有 `shell` 工具；工具定义硬编码在程序里，改动 JSONL 无法改变模型能力边界。

## 2. 安装

需要 Rust 工具链（edition 2024+，推荐最新 stable）。

```bash
cargo build --release
# Linux/macOS: target/release/gish
# Windows:     target\release\gish.exe
```

把二进制所在目录加入 `PATH`，或直接用完整路径调用。检查安装：`gish --version`。项目自身构建度量见 [README](../README.md#构建与度量)。

## 3. 设置 API Key

API key 只从环境变量 `DEEPSEEK_API_KEY` 读取，不会写入 context、配置文件或日志。

```bash
# bash / zsh（当前终端）
export DEEPSEEK_API_KEY=sk-...

# PowerShell
$env:DEEPSEEK_API_KEY = "sk-..."

# cmd.exe
set DEEPSEEK_API_KEY=sk-...
```

需要持久化时写进 shell 的 profile（如 `~/.bashrc`、PowerShell `$PROFILE`），不要写进项目文件。未设置时 gish 在写文件、发请求之前以退出码 2 退出并提示 `gish: DEEPSEEK_API_KEY not set`。

## 4. 第一次运行

```bash
# 1. 创建上下文（已存在会报错退出，不覆盖）
gish --init --context-file ctx.jsonl

# 2. 发起任务（三种输入途径任选其一）
gish --context-file ctx.jsonl "列出当前目录的 .rs 文件并总结"
gish --context-file ctx.jsonl --input-file prompt.txt
echo "解释 src/main.rs" | gish --context-file ctx.jsonl
```

注意：位置参数采用 greedy 解析，**所有选项必须写在消息文本之前**（`... --verbose "消息"` 正确；`... "消息" --verbose` 会把 `--verbose` 当成消息的一部分）。

`--init` 生成的模板是一行 system 消息，内容只是起点，可按需修改。stdout 只有模型最终回答，可直接接管道：

```bash
gish --context-file ctx.jsonl "总结这个仓库" > answer.txt
gish --context-file ctx.jsonl "总结这个仓库" | head -20
```

查看进度/用量用 `--verbose`（写 stderr，不污染 stdout）。

## 5. 日常使用

### 5.1 继续对话

对同一个 `ctx.jsonl` 再执行一次并给出新输入即可。gish 会加载全部历史、追加新 user 行、继续调用工具，直到给出最终文本。

### 5.2 输入来源对照

| 途径 | 用法 | 说明 |
|---|---|---|
| 位置参数 | `gish --context-file ctx.jsonl "做 X"` | 多个参数以空格连接为一条消息 |
| 文件 | `gish --context-file ctx.jsonl --input-file task.md` | 读取文件全文作为一条 user 消息 |
| 管道/重定向 | `cat task.txt \| gish --context-file ctx.jsonl` | stdin 非终端且非空时读取全文 |
| JSONL 末尾待处理 user | 手动向文件末尾追加一行 `{"role":"user","content":"..."}` 后直接运行 `gish --context-file ctx.jsonl` | 最后一条消息是 user 时自动继续；否则退出 0 并提示无输入 |

一次运行只接受**一种**来源；同时提供多种（例如位置参数 + `--input-file`）会以退出码 2 报错，不会合并或猜测。成功识别的输入会被包装为一条 `{"role":"user","content":"..."}` 追加到文件末尾（追加，不替换）。

### 5.3 配置模型与端点

按优先级从高到低：`--model` → 项目级 `.gish.toml`（从当前目录向上查找，到 git 根停止）→ 用户级 `$XDG_CONFIG_HOME/gish/config.toml` 或 `~/.config/gish/config.toml` → 内置默认值（`base_url = https://api.deepseek.com`、`model = deepseek-flash`）。

项目 `.gish.toml` 示例：

```toml
base_url = "https://api.deepseek.com"
model = "deepseek-flash"
reasoning_effort = "high"   # 可选：minimal|low|medium|high|xhigh|max|ultra；不填则用厂商默认
```

逐级覆盖：上层出现的字段覆盖下层，未出现的继承下层。未知 key、非法值会以退出码 2 报错。详见 [config.md](config.md)。

## 6. 编辑 context.jsonl

每行一个 JSON 对象，例如一次带工具调用的对话：

```json
{"role":"system","content":"You are gish, a terminal agent. ..."}
{"role":"user","content":"列出 .rs 文件"}
{"role":"assistant","content":null,"reasoning_content":"...","tool_calls":[{"id":"call_1","type":"function","function":{"name":"shell","arguments":"{\"command\":\"Get-ChildItem -Filter *.rs\"}"}}]}
{"role":"tool","tool_call_id":"call_1","content":"exit_code: 0\nstdout:\ndemo.rs\n[exit 0, 0.2s]"}
{"role":"assistant","content":"当前目录有一个 demo.rs。","reasoning_content":"..."}
```

你可以：

- **删除失败的中间轮次**：删掉某一组 `assistant`(`tool_calls`) + 对应 `tool` 消息后，重新运行并给出新输入，模型会基于剩余历史继续。
- **自动修复配对**：如果只删了同一对中的任意一条（或只删了 assistant 的 `tool_calls`，或只删了 `tool` 结果），gish 加载时自动删除缺失的另一半并原子写回文件，同时在 stderr 逐条警告修复了哪一行。多 `tool_calls` 中只缺失部分时，保留匹配成功的对，删除未匹配的调用与孤儿响应；assistant 若因此没有 `tool_calls` 且无文本则整行删除，有文本则保留为纯文本回答。规则与警告格式见 [context.md](context.md#工具调用配对的自动修复)。
- **手动准备输入**：在文件末尾追加 `{"role":"user","content":"继续..."}`，然后直接运行 gish。
- **编辑 system**：第一行是什么就是什么。运行期间若 system 被改（例如模型通过 shell 修改），结束时会警告 `system message was modified during this run; review context.jsonl`，不还原、不阻止。非第一行的 `system` 行会被忽略并警告。
- **非法行**：除首行外的非法 JSON 行会被跳过并警告（文件不会被改写）；空行忽略。首行必须是合法的 system 消息，否则报错退出 1。

编辑时避免把 `tool_call_id` 改成不匹配的值——自动修复会把它当作孤儿删除。

## 7. Shell 工具行为

- 每次调用在独立进程中执行，工作目录继承 gish 的当前目录（`cd` 不会保留到下一次调用）；stdin 指向空设备，命令不会等待输入。
- 非零退出码是正常结果，模型会看到 `exit_code: N`；只有 shell 无法启动时才是工具错误。
- 输出为 stdout + stderr 合并文本；超过 100,000 字符时中间截断，完整输出路径附在 tool result 末尾。
- 默认超时 600 秒，模型可传 `timeout_s`（1–3600）；越界会被拒绝且命令不执行；超时会杀掉整个进程树。
- Windows 自动选用 `pwsh`（若在 PATH 中）否则 `powershell.exe`；Unix 使用 `$SHELL`（默认 `bash`）。PowerShell 5.1 下强制 UTF-8 输出，包括语法错误信息。详见 [shell.md](shell.md)。

## 8. 用量、缓存与成本观察

`--verbose` 时每轮请求在 stderr 输出：

```text
gish: usage prompt=438 completion=101 cache_hit=256 cache_miss=182
```

- `prompt` / `completion`：输入与输出 token 数。
- `cache_hit` / `cache_miss`：命中/未命中 DeepSeek 前缀缓存的 prompt token（同时兼容 OpenAI 嵌套字段）。
- 想提高命中率：复用同一个 context；不要修改已有历史行（保持前缀一致）；重复跑相同开头的任务也能命中 system 前缀。

## 9. 退出码与排错

| 码 | 含义 | 常见处理 |
|---|---|---|
| 0 | 成功 / `--init` / `--version` / 无待处理输入 | 正常 |
| 1 | 运行时错误：I/O、JSONL 解析、provider 响应解析/网络错误 | 看 stderr 提示；`--verbose` 重试 |
| 2 | 配置/使用错误：缺 API key、context 不存在、多输入来源、配置非法、`--init` 目标已存在 | 按提示修正 |
| 3 | 达到 `MAX_TURNS = 16` 仍未得到最终文本 | 查看 JSONL 末尾 tool result 与 stderr 摘要，缩小任务或继续运行 |
| 4 | Provider 返回 HTTP 非 2xx | stderr 有状态码与响应体前 500 字符；常见：模型名不存在、余额不足、请求体被 API 拒绝 |

常见现象：

- 无输出且退出 0：stderr 有 `no pending user input...`，说明没有新输入且末尾不是 user；提供输入后再运行。
- 首次请求 HTTP 400 且提示 tool 消息不匹配：检查 context 中是否有配对错误——正常加载会自动修复；若仍失败，查看 stderr 的修复警告或手工检查。
- 中文乱码：Windows PowerShell 5.1 已由兼容层处理；若仍出现，检查是否使用了其他 shell 或输出被外部工具再次转码。

## 10. 多 agent 与递归派发

### 10.1 并行多个独立 agent（推荐）

每个 agent 使用独立的 context 文件与独立工作目录：

```bash
(cd workA && gish --context-file ctx.jsonl "任务 A") &
(cd workB && gish --context-file ctx.jsonl "任务 B") &
wait
```

互不干扰，可并行。**不要**让两个进程共享同一个 context 文件：gish 没有文件锁，并发追加可能交错，结果不可靠。

### 10.2 让 agent 递归调用 gish 派发子 agent

模型可以通过 shell 直接运行 gish（子进程继承环境变量 `DEEPSEEK_API_KEY`）。准备子任务的 context 后，在父任务中描述命令即可：

```bash
# 子 agent 的上下文（待处理 user）
gish --init --context-file child.jsonl
printf '{"role":"user","content":"只回复 CHILD_OK"}\n' >> child.jsonl

# 父 agent 被要求运行：
#   /path/to/gish --context-file child.jsonl
gish --context-file parent.jsonl "请用 shell 运行 <gish 路径> --context-file child.jsonl 并把 stdout 原样回复给我"
```

实测两级递归可用（parent → child → grandchild）。注意：没有递归深度限制或 token 预算控制，每层都会增加请求与费用；应在 prompt 中明确子任务边界。更多实测数据见 [experiments.md](experiments.md)。

## 11. 安全边界与限制

- 模型可以执行任意 shell 命令，包括修改 `context.jsonl` 本身。system 哈希检查只在运行结束时发出警告，不阻止、不还原。请只在信任的环境与任务中使用，并在运行后检查警告。
- `MAX_TURNS = 16`、超时/截断常量不可配置；模型陷入循环时只能等待上限或终止进程。
- v1 不支持流式输出、并行工具调用（多个 `tool_calls` 只执行第一个并警告）、沙箱/审批流、session 恢复。
- context 中的历史会全部发送给 DeepSeek API；不要放入你不希望外传的敏感信息。

## 12. 验证安装与行为

```bash
cargo test                    # 单元 + CLI + 本地 mock 端到端测试，不消耗 API 配额
GISH_INTEGRATION=1 DEEPSEEK_API_KEY=... cargo test --test integration -- --nocapture   # 真实 API 闭环
```

测试覆盖范围见 [testing.md](testing.md)。
