# CLI 接口

需求依据见 [SPEC.md](./SPEC.md) §5 与 §7；完整上手教程见 [guide.md](guide.md)。

## 用法

```text
gish [OPTIONS] [MESSAGE...]
gish --init [--context-jsonl <path>]
gish --version
```

## 参数

| 参数 | 简写 | 说明 |
|---|---|---|
| `--context-jsonl <path>` | `-c` | JSONL 上下文文件；默认 `gish.jsonl` |
| `--config <path>` | `-f` | 指定 TOML 配置文件；给出后**不再**自动查找 `gish.toml` / 用户配置，仅使用内置默认值 + 该文件。文件不存在或非法则退出 2 |
| `--input <value>` | 无 | 一条 user 输入：值为**已存在文件路径**时读取文件全文，否则按字面文本处理 |
| `--init` | `-i` | 生成上下文模板（默认 `gish.jsonl`；已存在则退出 2 不覆盖）以及 `gish.toml` 配置模板（`[gish]` 显式填写默认值、`[provider]` 全部注释掉，含 `# api_key`；目标路径为 `-f` 指定的文件或默认 `gish.toml`；已存在则保留原文件并在 stderr 提示）后退出 0 |
| `--version` | `-V` | 打印 `gish <version>` 后退出 0 |
| `--verbose` | `-v` | 在 stderr 输出统一的 `word=value` 分层信息：运行头、每轮 `tokens`/`cache`/耗时、结束 `summary`（含单位 `s`；格式见 [guide.md](guide.md#8-用量缓存与过程观察)）；配置中 `verbose = true` 等效 |
| `--show-tool-calls` | 无 | 在 stderr 以 `gish> <command>` + 顶格 `timeout=<N>s`（上下空行分隔）输出模型工具调用；配置 `show_tool_calls = true` 等效 |
| `--show-tool-results` | 无 | 在 stderr 直接输出工具返回预览 + 顶格 `exitcode=... duration=...s chars=...`（上下空行分隔）；配置 `show_tool_results = true` 等效 |
| `--json` | `-j` | 完整执行 agent 流程，stdout 输出一份 JSON（含 API 原始响应、本次新增消息、内嵌完整工具输出）；schema 与错误格式见 [json.md](json.md)。不能与 `--init`/`--version` 同用 |
| `--help` | `-h` | 打印用法说明后退出 0 |
| `MESSAGE...` | — | 位置输入，与 `--input` 语义完全相同：多个参数以空格连接后，若结果是已存在文件路径则读取文件，否则作为字面文本 |

选项可以写在消息之前或之后（`gish "hi" -v` 与 `gish -v "hi"` 等价）。消息本身以 `-` 开头时用 `--` 结束选项解析（如 `gish -- "-v"`）。

`gish --input "hi"` 与 `gish "hi"` 等价；`gish --input prompt.txt` 与 `gish prompt.txt` 等价（当 `prompt.txt` 存在时读取其内容）。若想发送恰好与某个现有文件名相同的字面文本，可用管道 stdin 或手动向 JSONL 追加 user 行。

## 输入处理

可用来源：

1. `--input <value>`
2. 位置参数 `MESSAGE...`
3. 非终端的 stdin（管道/重定向，空 stdin 不算输入）

一次运行只接受**一种**来源；同时提供多种（如 `--input "a" "b"`）退出 2，不合并、不猜测。只有一种来源时，gish 先校验配置文件中的 `api_key`，再包装为 `{"role":"user","content":"..."}` 追加到上下文文件末尾（追加而非替换）。

三种来源都没有时：若 JSONL 最后一条消息是 `role: "user"`，则作为待处理输入运行；否则 stderr 输出提示并以退出码 0 退出：

```text
gish: no pending user input. Append a user message to the context file, or provide input via --input, positional argument, or stdin.
```

## 输出与诊断

- stdout 只输出模型最终文本（若末尾无换行会补一个换行）。
- 所有诊断、警告、进度、usage、工具展示、错误写入 stderr；`-v`/工具展示均为统一 `word=value` 风格，设计意图与示例见 [guide.md](guide.md#8-用量缓存与过程观察)。
- API key 不会出现在 stdout、JSONL 或日志中。

## 退出码

| 码 | 含义 |
|---|---|
| 0 | 成功：模型返回最终文本、`--init` 成功、`--version`、或无待处理输入 |
| 1 | 运行时错误：I/O、context 解析、provider 解析/传输失败 |
| 2 | 配置/使用错误：配置缺少 `api_key`、配置文件缺失或非法、上下文文件不存在且未 `--init`、参数错误、多输入来源、`--init` 目标已存在 |
| 3 | 配置了 `[gish] max_turns` 且达到上限仍未获得纯文本回答（默认无限轮，不会触发） |
| 4 | Provider 返回 HTTP 非 2xx |

## 错误信息要点

- `gish: api_key not set in config`
- `gish: --json cannot be combined with --init or --version`
- `gish: invalid configuration: <原因>`
- `gish: context file not found: <path>; run \`gish --init\` (or \`gish --init --context-jsonl <path>\`) first`
- `gish: multiple input sources provided; provide exactly one of --input, positional argument, or stdin`
- `gish: multiple tool_calls returned; only the first is executed`
- `gish: MAX_TURNS reached without final answer`（仅在配置了正整数 `[gish] max_turns` 并达到上限时出现，退出码 3）
