# JSON 输出格式

`-j/--json`（或 `[output] format = "json"`）让 gish 完整执行正常流程（输入、配置、shell、agent loop、JSONL 追加、自动修复、轮数上限、退出码都不变），但 **stdout 在运行正常结束（得到最终回答，或达到配置的 `max_turns`）时输出一份紧凑 JSON 对象**，而不是纯文本。错误一律写 stderr，stdout 不输出错误对象；`--json` 与 `--init`/`--version` 互斥（退出 2）。

## 结构（尽量贴近 OpenAI 原生消息格式）

```json
{
  "messages": [
    {
      "role": "assistant",
      "content": null,
      "reasoning_content": "仅 --show-thinking 时出现",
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
      "content": "exit_code: 0\nstdout:\n...\n[exit 0, 0.18s]"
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
- 只包含**本次运行中模型生成的消息**（不包含 user/system/历史上下文——它们已在 `gish.jsonl` 里）；每条都是 OpenAI Chat 原生 message 对象。
- 过滤规则：
  - 最终 assistant 消息总是包含；`reasoning_content` 仅在 `--show-thinking`/`[output] thinking = true` 时保留，否则省略；
  - `tools = "off"`：只输出最终 assistant 消息；
  - `tools = "call_only"`：额外输出带 `tool_calls` 的 assistant 消息，但不输出 `tool` 消息；
  - `tools = "all"`：额外输出带 `tool_calls` 的 assistant 消息 + 对应的 `tool` 消息；`tool.content` 为**模型可见的结果内容**（与 JSONL/模型一致，超 100k 时是截断版，不附加完整输出字段）；
  - 多个 `tool_calls` 只执行第一个，因此只把实际执行的调用写入上下文与输出。
- 最终回答即最后一条 assistant 的 `content`（不再额外包 `content` 顶层字段）；没有最终回答（达到配置的 `max_turns`）时 `messages` 里只有已产生的 assistant/tool 消息。

### `usage`
- **仅 `--show-metadata`（或 `[output] metadata = true`）时出现**；未开启时顶层只有 `messages` 一个字段。
- 汇总所有已返回 usage 的轮次：`prompt_tokens`、`completion_tokens`、`prompt_cache_hit_tokens`、`prompt_cache_miss_tokens`（DeepSeek 顶层字段；OpenAI 嵌套缓存字段由 gish 映射为 hit/miss）；从未收到 usage 时为 `null`；某一字段从未出现则省略该键。

## 行为说明

- stdout 在正常结束时才输出单个 JSON 对象（最后带换行），不提供实时事件流；需要过程观察可用纯文本模式，或将来另加事件流模式。
- 错误（配置/输入/HTTP/解析/传输等）只写 stderr，stdout 保持为空（纯文本模式下错误前已实时打印的内容可能保留）；退出码保持 0/1/2/3/4。
- `--show-metadata` 与纯文本输出同时生效时报错退出 2（`gish: --show-metadata requires JSON output (--json or [output] format = "json")`）。
- 无待处理输入时正常结束输出 `{"messages":[]}`（开启 metadata 时为 `{"messages":[],"usage":null}`），stderr 同时给出提示，退出 0。
- JSON 的 stdout 永远不含 ANSI 颜色（即使 `--color always`）；stderr 诊断仍可着色。
- 完整上下文始终保存在 `gish.jsonl`；JSON 只输出本次运行的新增量。shell 输出截断规则见 [shell.md](shell.md)。
