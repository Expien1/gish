# `--json` 输出

`-j/--json` 让 gish 完整执行正常流程（输入、配置、shell、agent loop、JSONL 追加、自动修复、轮数上限、退出码全部不变），但 stdout 只输出**一份紧凑 JSON 对象**（末尾换行），而不是最终文本。诊断、警告、进度、人类可读错误仍写 stderr。与 `--init`/`--version` 同时使用会以退出码 2 报错。

## 结构

```json
{
  "content": "最终回答文本，或 null",
  "responses": [ /* 每轮 /chat/completions 返回的完整原始响应对象 */ ],
  "messages": [ /* 本次运行新增到上下文的 OpenAI 格式消息 */ ],
  "tool_results": [ /* 每次工具执行的完整记录，含未截断输出 */ ],
  "error": null
}
```

### `content`
等价于普通模式下 stdout 打印的文本；达到配置的 `max_turns` 上限、出错或没有待处理输入时为 `null`。

### `responses`
每轮 API 调用返回的完整响应 JSON（保留 `id`、`object`、`model`、`choices`、`usage` 等全部字段），按发生顺序排列。直接按 OpenAI 格式访问即可，例如 `jq '.responses[-1].usage'`。

### `messages`
**仅本次运行新增并已追加到上下文 JSONL 的消息**（与文件中的格式一致），按顺序包含：本次新追加的 user（若通过 `--input`/位置参数/管道提供）、每轮 assistant 与 tool 消息、最终 assistant。上下文里已有的历史不在其中（外部读取 JSONL 拼接即可）。tool 消息的 `content` 是模型实际看到的版本；当输出超限时其中含截断标记。

### `tool_results`
每次模型发起的工具调用一条记录，与 `messages` 中的 tool 消息通过 `tool_call_id` 对应：

```json
{
  "tool_call_id": "call_1",
  "name": "shell",
  "arguments": "{\"command\":\"Get-ChildItem -Filter *.rs\"}",
  "command": "Get-ChildItem -Filter *.rs",
  "timeout_s": null,
  "exit_code": 0,
  "timed_out": false,
  "duration_s": 0.18,
  "output": "完整合并输出（不截断）",
  "output_truncated": false
}
```

- `arguments`：模型发送的原始 JSON 字符串；`command` / `timeout_s`：解析后的便捷字段（解析失败时为 `null`）。
- `output`：**完整 stdout+stderr 合并输出，不截断、全部内嵌**；`messages` 中的 tool 消息保留模型看到的（可能已被 100,000 字符中间截断的）版本。
- `output_truncated`：模型可见输出是否被截断；`true` 时可用 `messages` 对照模型可见内容、用 `output` 取完整内容。
- 参数非法、`timeout_s` 越界或 shell 无法启动时：`exit_code` 为 `-1`、`duration_s` 为 `null`、`output` 为错误文本。
- 超时时 `exit_code` 为 `null`、`timed_out` 为 `true`。

### `error`
成功为 `null`；失败时为对象：

```json
{"type":"http","status":400,"message":"provider returned HTTP 400","body":"原始错误响应体"}
```

- `type` 取值：`config`（配置/密钥/上下文文件不存在）、`input`（多输入来源等）、`http`（附 `status`、`body`）、`parse`（附 `body`）、`transport`、`max_turns`（达到配置的正整数 `[gish] max_turns` 上限；默认无限不会触发）、`runtime`（I/O/解析等）、`usage`（`--json` 与 `--init`/`--version` 冲突）；
- stdout 始终是合法 JSON，退出码保持原有语义（0/1/2/3/4）；
- 运行中途失败时，已完成的 `responses`/`messages`/`tool_results` 仍保留。

## 说明

- 不输出 `summary`/`cache_rate`/`schema` 等派生或 gish 专属包装字段；统计从 `responses[].usage` 自行汇总。
- `-v`、`--show-tool-calls`、`--show-tool-results` 只影响 stderr，可与 `--json` 共存。
- 内嵌完整工具输出可能使 JSON 很大（工具执行本身的输出不设上限），这是 raw 数据的预期行为。
- 退出码与上下文文件行为见 [cli.md](cli.md) 与 [context.md](context.md)；shell 截断规则见 [shell.md](shell.md)。
