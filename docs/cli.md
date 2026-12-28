# CLI 接口

需求依据见 [SPEC.md](./SPEC.md) §5 与 §7。

## 用法

```text
gish --context-file <path> [OPTIONS] [MESSAGE...]
gish --init --context-file <path>
gish --version
```

| 参数 | 说明 |
|---|---|
| `--context-file <path>` | 必填（`--version` 除外）：JSONL 文件路径 |
| `--input-file <path>` | 读取文件内容作为一条 user 消息追加 |
| `--model <name>` | 覆盖配置文件中的模型名 |
| `--init` | 生成初始模板后退出 0；文件已存在则退出 2，不覆盖 |
| `--version` | 打印 `gish <version>` 后退出 0 |
| `--verbose` | 将 `usage` 的 prompt/completion/缓存命中/未命中 token 数写到 stderr |
| `MESSAGE...` | 位置参数（多个参数以空格连接）作为一条 user 消息追加；采用 greedy 解析，选项必须写在 `MESSAGE` 之前 |

## 输入处理

优先级/来源（同时提供多种来源时退出 2，不合并、不猜测）：

1. `--input-file <path>`：读取全文追加为一条 user 消息。
2. 非终端的 stdin（管道/重定向）：读取全文追加；空 stdin 不算输入。
3. 位置参数：以空格连接后追加。
4. 以上都没有时，若 JSONL 最后一条消息是 `role: "user"` 则作为待处理输入；否则输出提示并退出 0。

只有一种来源时，gish 先校验 API key，再包装为 `{"role":"user","content":"..."}` 追加到文件末尾（追加而非替换）。

无任何输入时 stderr：

```text
gish: no pending user input. Append a user message to context.jsonl, or provide input via --input-file, stdin, or argument.
```

## 输出与诊断

- stdout 只输出模型最终文本（若末尾无换行会补一个换行）。
- 所有诊断、警告、进度、usage、错误写入 stderr。
- API key 不会出现在 stdout、JSONL 或日志中。

## 退出码

| 码 | 含义 |
|---|---|
| 0 | 成功：模型返回最终文本、`--init` 成功、`--version`、或无待处理输入 |
| 1 | 运行时错误：I/O、context 解析、provider 解析/传输失败 |
| 2 | 配置错误：API key 未设置、context 文件不存在且未 `--init`、参数错误、多输入来源、配置非法、`--init` 目标已存在 |
| 3 | `MAX_TURNS` 达到上限未获得纯文本回答 |
| 4 | Provider 返回 HTTP 非 2xx |

## 错误信息要点

- `gish: DEEPSEEK_API_KEY not set`
- `gish: context file not found: <path>; run \`gish --init --context-file <path>\` first`
- `gish: multiple input sources provided; provide exactly one of --input-file, stdin, or positional argument`
- `gish: multiple tool_calls returned; only the first is executed`
- `gish: MAX_TURNS reached without final answer`
