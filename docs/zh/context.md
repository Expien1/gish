# 上下文 JSONL 规范

上下文 JSONL 是 gish 唯一的持久状态；默认文件名为 `gish.jsonl`（`-c/--context` 可改）。需求见 [SPEC.md：上下文 JSONL 规范](./SPEC.md#4-上下文-jsonl-规范) 与 [系统完整性检查](./SPEC.md#11-系统完整性检查)。

## 文件结构

- 第 1 行必须是带 `role: "system"` 的 JSON 对象；`gish --init` 写入极简模板，用户可自由编辑。
- 第 2..N 行按时间顺序追加 `user` / `assistant` / `tool` 消息；gish 按文件顺序把它们原样作为 `messages` 发送。
- 第 1 行之外的 `system` 消息在加载时被忽略，并在 stderr 警告：`gish: system message at line N ignored; system must be first line`。
- 第 1 行之后的非法 JSON 行会被删除并原子写回，行号和原因在 stderr 报告；首行缺失、非法或不是 system 是错误（退出 1，文件不动）。
- 空行忽略。

## 消息字段

| role | 必填字段 | 备注 |
|---|---|---|
| `system` | `content` | 只允许出现在第 1 行 |
| `user` | `content` | 外部输入由 gish 包装并追加 |
| `assistant`（文本） | `content`，可选 `reasoning_content` | 模型返回 `reasoning_content` 时必须保存 |
| `assistant`（工具调用） | `content: null`，`tool_calls`，可选 `reasoning_content` | 每个 `tool_calls` 条目含 `id`、`type`、`function.name`、`function.arguments`（JSON 字符串） |
| `tool` | `tool_call_id`，`content` | `content` 是合并后的 shell 输出 + 状态行 |

provider 返回的未知字段（例如豆包在消息层的 `encrypted_content`，或 `tool_calls` 条目 / `function` 对象内部的额外字段）会原样保留在 JSONL 行中，并在之后每次请求时回放；gish 从不解释或修复它们。它们也会出现在产生它们的运行对应的结构化输出（`--format json`/`jsonl`）中。

在带 `tools` 的思考模式请求中，`reasoning_content` 必须完整回放（否则 DeepSeek 返回 HTTP 400）；缺失时序列化会省略它，而 `content` 总是存在（工具调用消息为 `null`）。实测如今的 DeepSeek 接受缺少 `reasoning_content` 的历史，但 gish 仍始终保存并回放它（规范要求，也防范厂商策略变化）。

## 追加与初始化

- `--init` 使用 `create_new`（默认 `gish.jsonl`），文件已存在时以退出码 2 报错；绝不覆盖。
- 默认 system 行是内置的极简提示词；`gish --init` 可从位置参数（文本或已存在文件内容）或管道 stdin（去掉开头 UTF-8 BOM）获取系统提示词，规则与运行时输入相同；见 [cli.md](cli.md)。
- 追加时若文件末尾缺少换行会先补一个换行，写入紧凑 JSON 行，然后 `sync_all`。
- 工具 schema 硬编码在 [tools.rs](../../src/tools.rs) 中，从不存入 JSONL；编辑上下文无法扩大模型能力。

## 写回

默认每次运行都会写入：输入的 user 消息、生成的 assistant/tool 消息，以及 `[repair]` 修复（触发时）。`[runtime] save_context = false`（CLI `--no-save`）用于不想被记住的临时一轮：文件只作为快照读取一次，在内存中修复，从不写入，因此下一次运行从不变的文件开始（配置侧的写回，例如 api_key 混淆与 shell 路径，不受影响）。内存模式在轮次之间不重新读取文件，因此运行期间通过 shell 对上下文文件所做的编辑对后续轮次不可见。输出格式从不改变写回行为。

## 上下文自动修复（删除优先）

加载时（运行开始以及循环每次重载），gish 默认只删除**确定不可用**的内容，并原子写回修复后的文件（未改动的行保留原始文本与格式），每次删除都在 stderr 报告。无法通过删除修复的问题直接报错；不做推测性删除。

| 情况 | 处理方式 | 警告/结果示例 |
|---|---|---|
| 首行缺失/非法 JSON，或首行不是 `system` | **报错并退出**，文件不动 | `line 1: first line must be a system message...` |
| 第 1 行之后的非法 JSON / 无法解析的消息行 | 删除该行并写回 | `line 4: removed invalid JSON line (...)` |
| `tool` 消息前面没有包含其 `tool_call_id` 的 assistant `tool_calls` | 删除该 `tool` 行 | `line 3: dropped orphan tool message (tool_call_id \`call_x\`)` |
| assistant `tool_call` 没有匹配的 `tool` 响应 | 删除该 `tool_call`；若 assistant 随后没有 `tool_calls`：`content` 非空则保留为纯文本 assistant，否则删除该 assistant 行 | `line 3: dropped tool_call \`call_x\` (no matching tool message)` / `line 3: dropped assistant tool-call message (no matching tool responses)` |
| assistant 有多个 `tool_calls`，只有部分匹配 | 保留匹配的调用与 `tool` 消息，删除其余调用和孤儿 `tool` | 同上 |
| 第 1 行之外的 `system` 消息 | 继续忽略该行并警告（不发送、不删除） | `system message at line N ignored; system must be first line`（stderr 前缀 `gish: `） |
| **未知 `role`** 或其他 API 是否接受不确定的语义 | **不修复/删除**；原样发送，由 API 决定（出错则退出 4） | provider 错误写入 stderr |
| 完整配对 / 正常行 | 文件不动（保留原始文本/格式） | 无 |

**修复开关**（`[repair]`，默认均为 `true`）：`invalid_lines = false` 时，第 1 行之后的非法行不会被删除，而是带行号报错并退出 1；`tool_pairing = false` 时，任何配对问题都不会被删除，而是列出所有问题行并退出 1。两者都不修改文件，也不发送请求。忽略非首行 `system` 不属于这些开关控制。

手工编辑时，请整组删除失败的 `assistant(tool_calls)` + `tool` 消息后继续；只删一半会被 `[repair]` 修复（关闭修复时则退出 1 报错）。修复是幂等的：重新加载已修复的文件不会再产生新警告。空行忽略（不写回）。

## System 哈希检查

运行开始时，gish 记录第 1 行规范 JSON 的 FNV-1a 64 位哈希，结束时重新加载并比较。如果运行期间被修改（例如模型通过 shell 编辑 JSONL），stderr 打印：

```text
gish: system message was modified during this run; review the context file
```

不还原也不阻止；下一次运行会加载修改后的 system。这是一个可见性机制，不是沙箱。
