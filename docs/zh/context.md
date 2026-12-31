# 上下文 JSONL 规范

上下文 JSONL 是 gish 唯一持久状态，默认文件名 `gish.jsonl`（`-c/--context` 可改路径）。需求依据见 [SPEC.md：上下文 JSONL 规范](./SPEC.md#4-上下文-jsonl-规范)、[System 完整性检查](./SPEC.md#11-system-完整性检查)。

## 文件结构

- 第 1 行必须是 `role: "system"` 的 JSON 对象；`gish --init` 写入极简模板，用户可自由编辑。
- 第 2..N 行按时间顺序追加 `user` / `assistant` / `tool` 消息，gish 按行序原样作为 `messages` 发送。
- 非第一行的 `system` 消息在加载时被忽略，stderr 警告：`gish: system message at line N ignored; system must be first line`。
- 首行之后的非法 JSON 行会被删除并原子写回文件，stderr 通知行号与原因；首行缺失、首行非法或首行不是 system 则报错退出（退出码 1，不修改文件）。
- 空行被忽略。

## 消息字段

| role | 必需字段 | 说明 |
|---|---|---|
| `system` | `content` | 只能出现在第 1 行 |
| `user` | `content` | 外部输入由 gish 包装追加 |
| `assistant`（文本） | `content`、可选 `reasoning_content` | 模型返回 `reasoning_content` 时必须保存 |
| `assistant`（工具调用） | `content: null`、`tool_calls`、可选 `reasoning_content` | `tool_calls` 各项含 `id`、`type`、`function.name`、`function.arguments`（JSON 字符串） |
| `tool` | `tool_call_id`、`content` | `content` 为 shell 合并输出 + 状态行 |

`reasoning_content` 在思考模式 + `tools` 的请求中必须完整回传（否则 DeepSeek 返回 HTTP 400）；序列化时缺失则省略字段，`content` 字段始终存在（工具调用时为 `null`）。实测当前 DeepSeek 接受历史缺少 `reasoning_content` 的请求，但 gish 仍始终保存并回传（规范要求，防止厂商策略变化）。

## 追加与初始化

- `--init` 使用 `create_new` 创建文件（未指定路径时为 `gish.jsonl`），已存在时报错退出 2，不覆盖。
- 首行 system 内容默认是内置极简提示词；`gish --init` 可用位置参数（文本或已存在文件全文）或管道 stdin 指定 system 提示词（去掉开头 UTF-8 BOM），规则与运行输入一致，详见 [cli.md](cli.md)。
- 追加时若原文件末尾缺少换行会先补换行，然后写入一行紧凑 JSON 并 `sync_all`。
- 工具 schema 硬编码在 [openai_compat.rs](../../src/provider/openai_compat.rs)，不进入 JSONL，用户无法通过编辑上下文扩大模型能力。

## 上下文自动修复（删除优先）

加载 context（每次运行开始及循环内每轮重载）时，默认只删除**确定不可用**的内容，并把修复后的文件原子写回（保留未改动行的原始文本与格式），在 stderr 逐条通知删除了什么。无法通过删减修复的问题直接报错，不做猜测性删除。

| 情况 | 处理 | 警告/结果示例 |
|---|---|---|
| 首行缺失、首行非法 JSON、首行不是 `system` | **报错退出**，不修改文件 | `line 1: first line must be a system message...` |
| 第 1 行之后的非法 JSON / 无法解析为 message 的行 | 删除该行并写回 | `line 4: removed invalid JSON line (...)` |
| `tool` 消息前没有包含其 `tool_call_id` 的 assistant `tool_calls` | 删除该 `tool` 行 | `line 3: dropped orphan tool message (tool_call_id \`call_x\`)` |
| assistant 某个 `tool_call` 之后没有对应的 `tool` 响应 | 删除该 `tool_call`；若 assistant 因此没有任何 `tool_calls`：有非空 `content` 则保留为纯文本 assistant，否则删除该 assistant 行 | `line 3: dropped tool_call \`call_x\` (no matching tool message)` / `line 3: dropped assistant tool-call message (no matching tool responses)` |
| assistant 有多个 `tool_calls`，只匹配到一部分 | 保留匹配成功的 `tool_call` 及其 `tool` 消息，其余 `tool_call` 与孤儿 `tool` 一并删除 | 同上 |
| 非第一行的 `system` 消息 | 保持忽略该行并警告（不发送、不删文件行） | `system message at line N ignored; system must be first line`（stderr 前缀 `gish: `） |
| **未知 `role`** 或其他不确定 API 是否接受的语义问题 | **不修复、不删除**，原样发送给 API，由 API 决定（返回错误则退出码 4） | provider 返回的错误写 stderr |
| 配对完整 / 正常行 | 不改动文件（保留原始行文本与格式） | 无 |

**修复开关**（`[repair]`，默认均 `true`）：`invalid_lines = false` 时首行后的非法 JSON 行不再删除，而是带行号报错退出 1；`tool_pairing = false` 时任何上述配对问题都不删除，而是列出所有问题行报错退出 1。两种情况都不修改文件、不发起请求。非第一行 `system` 的忽略警告不属于修复开关范围。

手工编辑建议删除整组失败的 `assistant(tool_calls)` + `tool` 消息后继续任务；只删其中一半由 `[repair]` 自动修复（关闭修复时则报错退出 1）。修复是幂等的：修复后文件再加载不会产生新的警告。空行会被忽略（不写回）。

## System 哈希检查

运行开始记录第 1 行消息规范化 JSON 的 FNV-1a 64 位哈希；运行结束重新加载并比较。若期间被修改（例如模型通过 shell 改了 JSONL），stderr 输出：

```text
gish: system message was modified during this run; review the context file
```

不还原、不阻止；下一次运行加载修改后的 system。这是可见性机制而非沙箱。
