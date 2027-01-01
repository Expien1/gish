# JSON 输出格式

`--format json`（或 `[output] format = "json"`）完整执行正常流程（输入、配置、shell、agent 循环、JSONL 追加、自动修复、轮数上限、退出码都不变），但 **stdout 在运行正常结束（得到最终回答，或达到配置的 `max_turns`）时打印一个紧凑 JSON 对象**，而不是纯文本。错误总是走 stderr；stdout 从不承载错误对象；`--format` 与 `--init`/`--version`/`--obfuscate-key` 以及预览（`--print-request`/`--dry-run`）冲突（退出 2）；JSON 输出与流式（`--stream`/`[output] stream = true`）冲突。

## 结构（尽量贴近 OpenAI 原生消息格式）

```json
{
  "messages": [
    {
      "role": "assistant",
      "content": null,
      "reasoning_content": "仅 --thinking-output 时出现",
      "tool_calls": [
        {
          "id": "call_1",
          "type": "function",
          "function": { "name": "shell", "arguments": "{\"command\":\"Get-ChildItem -Filter *.rs\"}" }
        }
      ]
    },
    {
      "role": "tool",
      "tool_call_id": "call_1",
      "content": "demo.rs\n[exit: 0, 0.18s]"
    },
    {
      "role": "assistant",
      "content": "最终回答"
    }
  ],
  "usage": {
    "prompt_tokens": 1020,
    "completion_tokens": 167,
    "prompt_cache_hit_tokens": 640,
    "prompt_cache_miss_tokens": 380
  }
}
```

### `messages`

- 只包含**本次运行中由模型生成的消息**（不含 user/system/历史上下文——它们都在 `gish.jsonl` 中）；每条都是 OpenAI Chat 原生 message 对象。
- 过滤规则：
  - 最终 assistant 消息总是包含；`reasoning_content` 仅在使用 `--thinking-output`/`[output] thinking = true` 时保留，否则省略；
  - `tools = "off"`：只输出最终 assistant 消息；
  - `tools = "call_only"`：额外包含带 `tool_calls` 的 assistant 消息，但不含 `tool` 消息；
  - `tools = "all"`：额外包含 assistant `tool_calls` 消息 + 对应的 `tool` 消息；`tool.content` 是**模型可见的结果**（与 JSONL/模型视图一致；超过 100k 时截断，不附加额外完整输出字段）；
  - 返回多个 `tool_calls` 时只执行第一个，因此只有被执行的调用会写入上下文与输出。
- 模型消息和工具调用上的未知厂商字段（如 `encrypted_content`）会原样包含，与 JSONL 中一样；gish 不过滤它们。
- 最终回答就是最后一条 assistant 消息的 `content`（没有额外的顶层 `content` 字段）；没有最终回答（达到 `max_turns`）时，`messages` 只包含已产生的 assistant/tool 消息。

### `usage`

- **仅在 `--metadata-output`（或 `[output] metadata = true`）时出现**；否则顶层只有 `messages`。
- 汇总所有报告过 usage 的轮次：`prompt_tokens`、`completion_tokens`、`prompt_cache_hit_tokens`、`prompt_cache_miss_tokens`（DeepSeek 顶层字段；OpenAI 嵌套缓存字段由 gish 映射为 hit/miss）；如果从未报告过 usage 则为 `null`；某字段从未出现则该键省略。

## 行为说明

- stdout 只在正常完成时打印这一个 JSON 对象（带结尾换行）；JSON 输出从不流式。流式（`-s/--stream` 或 `[output] stream = true`）要求纯文本输出，与 JSON 输出冲突（退出 2）。
- 错误（配置/输入/HTTP/解析/传输等）只写 stderr，stdout 保持为空（在纯文本模式下，出错前已经打印的内容可能保留）；退出码仍为 0/1/2/3/4。
- `--metadata-output`（或 `[output] metadata = true`）与纯文本输出同时使用会以退出码 2 退出（`gish: --metadata-output requires JSON output (--format json or [output] format = "json")`）。
- 无待处理输入时，正常完成打印 `{"messages":[]}`（带 metadata 时为 `{"messages":[],"usage":null}`），向 stderr 写入提示，并以 0 退出。
- JSON stdout 永不含 ANSI 颜色（即便 `--color always`）；stderr 诊断仍可着色。CLI `--format text`/`--no-thinking-output`/`--no-metadata-output` 可双向覆盖对应配置值。
- 完整上下文保存在 `gish.jsonl`；JSON 只输出本次运行的新增量。输出截断规则见 [shell.md](shell.md)。
