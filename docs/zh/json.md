# JSON 与 JSONL 输出格式

`--format json` 与 `--format jsonl`（或 `[output] format = "json"` / `"jsonl"`）会完整执行正常流程（输入、配置、shell、agent 循环、JSONL 写回、自动修复、轮数上限、退出码都不变），但 **stdout 在运行正常结束时（得到最终回答，或达到配置的 `max_turns`）打印结构化 JSON**，而不是纯文本。输出格式只选择 stdout 的序列化方式，从不改变写入上下文文件的内容（这由 `--save`/`--no-save` 控制）。

错误总是走 stderr；stdout 从不承载错误对象；`--format` 与 `--init`/`--version`/`--obfuscate-key` 以及预览（`--print-request`/`--dry-run`）冲突（退出 2）；结构化输出（`json` 或 `jsonl`）与流式（`--stream`/`[output] stream = true`）冲突。

两种格式报告**相同的消息集合**：本次运行中模型生成的消息（不含 user/system/历史——那些都在 `gish.jsonl` 中），按生成顺序排列，按 `tools`/`thinking` 过滤。它们只在序列化上不同（并且只有 `json` 支持 `--metadata-output`）。

## `json`：结束时一个对象

```json
{
  "messages": [
    {
      "role": "assistant",
      "content": null,
      "reasoning_content": "only present with --thinking-output",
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
      "content": "final answer"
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
  - `tools = "off"`：只输出最终 assistant 消息；带 `tool_calls` 的 assistant 消息与 `tool` 消息一起省略（整对消失）；
  - `tools = "call_only"`：额外包含带 `tool_calls` 的 assistant 消息，但不含 `tool` 消息；
  - `tools = "all"`：额外包含 assistant `tool_calls` 消息 + 对应的 `tool` 消息；`tool.content` 是**模型可见的结果**（与 JSONL/模型视图一致；按 `[runtime] max_tool_result_chars` 截断，默认 20,000，不附加额外的完整输出字段）；
  - 返回多个 `tool_calls` 时只执行第一个，因此只有被执行的调用会写入上下文与输出。
- 模型消息和工具调用上的未知厂商字段（如 `encrypted_content`）会原样包含，与 JSONL 中一样；gish 不过滤它们。
- 最终回答就是最后一条 assistant 消息的 `content`（没有额外的顶层 `content` 字段）；没有最终回答（达到 `max_turns`）时，`messages` 只包含已产生的 assistant/tool 消息。

### `usage`

- **仅在 `--metadata-output`（或 `[output] metadata = true`）时出现**；否则顶层只有 `messages`。
- 汇总所有报告过 usage 的轮次：`prompt_tokens`、`completion_tokens`、`prompt_cache_hit_tokens`、`prompt_cache_miss_tokens`（DeepSeek 顶层字段；OpenAI 嵌套缓存字段由 gish 映射为 hit/miss）；如果从未报告过 usage 则为 `null`；某字段从未出现则该键省略。

## `jsonl`：每行一个 JSON 对象

同一过滤集合中的每条消息作为一行紧凑 JSON 对象打印（JSON Lines）：没有 `messages` 包装，没有 `usage`，没有尾部数组括号。

```jsonl
{"content":null,"reasoning_content":"...","role":"assistant","tool_calls":[...]}
{"content":"demo.rs\n[exit: 0, 0.18s]","role":"tool","tool_call_id":"call_1"}
{"content":"final answer","reasoning_content":"...","role":"assistant"}
```

规则：

- 与 `json` 的 `messages` 使用相同的消息集合和过滤器；**`user` 消息是输入，从不打印**。
- 过滤以对象为单位并保持工具配对：`tools = "off"` 会把 assistant `tool_calls` 对象与其 `tool` 响应对象一起丢弃（不会留下孤儿半对）；`tools = "all"` 两者都保留；`tools = "call_only"` 保留 assistant `tool_calls` 对象但不带 `tool` 响应——**该输出不保证是合法的独立上下文**（带 `tool_calls` 却没有匹配 `tool` 回复的消息是未配对的；gish 自己的 `[repair] tool_pairing` 会丢弃它）。如果输出需要重新作为上下文使用，请选择 `off` 或 `all`。
- `thinking = false` 会从每个对象中去掉 `reasoning_content`。如果这导致 assistant 对象为空（无 `tool_calls`、`content` 为 `null` 或 `""`、无 `tool_call_id`、无 provider 额外字段、也没有剩余推理），整个对象会被**省略**：只打印有实质内容的消息。`role: "tool"` 对象从不因此被丢弃，所以工具配对保持完整；provider 额外字段（`encrypted_content` 等）算作内容并保留。
- 空对象规则的后果：最终回答为空文本且只有推理时，可能输出**零行**（退出 0）。使用 `--thinking-output` 会保留推理，因此该对象会被打印。
- 使用 `--thinking-output` 与 `--tool-output all` 时不剥离也不丢弃任何内容：打印的每一行与追加到上下文文件的模型生成行逐字节一致（仍然不含 user 行）。
- stdout 只在正常完成时打印这些行（得到最终回答或达到 `max_turns`），与 `json` 一样；从不流式，也从不着色。

## 行为说明

- 正常运行时：stdout 恰好得到一份文档（`json` 为单个 JSON 对象，`jsonl` 为零行或多行），带结尾换行；两种格式都不流式。流式（`-s/--stream` 或 `[output] stream = true`）要求纯文本输出，与 `json`/`jsonl` 输出冲突（退出 2）。
- 错误（配置/输入/HTTP/解析/传输等）只写 stderr，stdout 保持为空（在纯文本模式下，出错前已经打印的内容可能保留）；退出码仍为 0/1/2/3/4。
- 把 `--metadata-output`（或 `[output] metadata = true`）与 `--format json` 以外的任何输出同用都会以退出码 2 退出（`gish: --metadata-output requires JSON output (--format json or [output] format = "json")`）。
- 无待处理输入时，正常完成在 `json` 下打印 `{"messages":[]}`（带 metadata 时为 `{"messages":[],"usage":null}`），在 `jsonl` 下打印**什么都不打**（零行），向 stderr 写入提示，并以 0 退出。
- 结构化 stdout（`json` 和 `jsonl`）永不含 ANSI 颜色（即便 `--color always`）；stderr 诊断仍可着色。CLI `--format text`/`--no-thinking-output`/`--no-metadata-output` 可双向覆盖对应配置值。
- 完整上下文保存在 `gish.jsonl`；结构化输出只报告本次运行中模型生成的消息。`--save`/`--no-save` 控制是否写入上下文文件；输出格式从不影响写回。输出截断规则见 [shell.md](shell.md)。
