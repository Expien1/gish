# context.jsonl 规范

`context.jsonl` 是 gish 唯一持久状态。需求依据见 [SPEC.md](../SPEC.md) §4 与 §11。

## 文件结构

- 第 1 行必须是 `role: "system"` 的 JSON 对象；`gish --init` 写入极简模板，用户可自由编辑。
- 第 2..N 行按时间顺序追加 `user` / `assistant` / `tool` 消息，gish 按行序原样作为 `messages` 发送。
- 非第一行的 `system` 消息在加载时被忽略，stderr 警告：`gish: system message at line N ignored; system must be first line`。
- 非首行非法 JSON 会跳过该行并警告；首行缺失、首行非法或首行不是 system 则报错退出（退出码 1）。
- 空行被忽略。

## 消息字段

| role | 必需字段 | 说明 |
|---|---|---|
| `system` | `content` | 只能出现在第 1 行 |
| `user` | `content` | 外部输入由 gish 包装追加 |
| `assistant`（文本） | `content`、可选 `reasoning_content` | 模型返回 `reasoning_content` 时必须保存 |
| `assistant`（工具调用） | `content: null`、`tool_calls`、可选 `reasoning_content` | `tool_calls` 各项含 `id`、`type`、`function.name`、`function.arguments`（JSON 字符串） |
| `tool` | `tool_call_id`、`content` | `content` 为 shell 合并输出 + 状态行 |

`reasoning_content` 在思考模式 + `tools` 的请求中必须完整回传（否则 DeepSeek 返回 HTTP 400）；序列化时缺失则省略字段，`content` 字段始终存在（工具调用时为 `null`）。

## 追加与初始化

- `--init` 使用 `create_new` 创建文件，已存在时报错退出 2，不覆盖。
- 追加时若原文件末尾缺少换行会先补换行，然后写入一行紧凑 JSON 并 `sync_all`。
- 工具 schema 硬编码在 [openai_compat.rs](../src/provider/openai_compat.rs)，不进入 JSONL，用户无法通过编辑上下文扩大模型能力。

## System 哈希检查

运行开始记录第 1 行消息规范化 JSON 的 FNV-1a 64 位哈希；运行结束重新加载并比较。若期间被修改（例如模型通过 shell 改了 JSONL），stderr 输出：

```text
gish: system message was modified during this run; review context.jsonl
```

不还原、不阻止；下一次运行加载修改后的 system。这是可见性机制而非沙箱。
