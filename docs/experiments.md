# 实测实验记录

环境：Windows 10 + PowerShell 5.1（Git Bash 下运行 gish）、`deepseek-flash`、release 二进制。所有数据来自真实 API 或本地 mock 服务器，未做模拟数据预测。

> 说明：实验执行时的 CLI/配置名较旧（`--context-file`、`.gish.toml`、环境变量 API key）；当前版本对应 `-c/--context-jsonl`、`gish.toml`（`api_key` 字段）、`--config`，实验结论仍适用。

## 1. 手工修改上下文

实验任务："运行命令读取 `config.txt`；若不存在回复“读取失败”"（文件确实不存在），首轮运行退出 0、4 次请求、JSONL 9 行（含 3 组工具调用）。

| 编辑方式 | 运行结果 | 结论 |
|---|---|---|
| 删除失败的 assistant(`tool_calls`) + tool 结果整对（第 3–4 行），创建 `config.txt` 后追问“重新读取并只回复内容” | 退出 0，stdout 为文件内容，JSONL 从 7 行增至 11 行且全部合法；2 次请求 `prompt=745 cache_hit=384`、`prompt=854 cache_hit=640` | 删掉完整失败交互后 agent 可继续完成任务；剩余历史中的 `reasoning_content`/`tool_calls` 正常回传 |
| 只删 assistant(`tool_calls`)，保留对应 `tool` 消息 | 退出 4；HTTP 400 `Messages with role 'tool' must be a response to a preceding message with 'tool_calls'` | 悬空 tool 消息会被 API 拒绝 |
| 保留 assistant(`tool_calls`)，只删 `tool` 消息 | 退出 4；HTTP 400 `An assistant message with 'tool_calls' must be followed by tool messages responding to each 'tool_call_id'` | 缺少 tool 响应同样被 API 拒绝 |
| 删除全部 assistant 历史中的 `reasoning_content` 字段后继续 | 退出 0，请求被接受（返回的 `reasoning_content` 为空串） | 本次测试中 DeepSeek 未强制要求回传历史 `reasoning_content`；gish 仍按 SPEC 始终保留并回传，以防厂商策略变化 |
| 运行期间由 shell 修改 system（mock 验证） | stderr 警告 `system message was modified during this run; review the context file`；下一轮请求加载修改后的 system | 哈希检查只提供可见性，不还原、不阻止 |

> 备注：以上悬空结构实验在自动修复功能加入之前执行，当时由 provider 返回 400。现在 `context::load` 会在加载时自动删除缺失配对的另一半并原子写回文件（警告示例见 [context.md](context.md#上下文自动修复删除优先)）。实测复验：副本 `ctx-dangling-tool.jsonl` 自动删除孤儿 tool 后继续运行，退出 0；`ctx-missing-tool.jsonl` 自动删除孤立 assistant tool-call 后文件被修复。修复后目录中删除失败整对继续任务的行为保持不变。

## 2. 多 agent

### 2.1 并行 + 独立 context（推荐）

两个 agent 各自在独立目录与独立上下文 JSONL 中并行运行：“用 shell 创建 `agent.txt` 并写入 A/B，然后确认”。

- 两者均退出 0，各自文件内容正确（A / B），互不干扰。
- 并行总耗时 **3.59s**；每个 agent 3 次请求：
  - A：`prompt=433 hit=256`、`prompt=758 hit=512`、`prompt=893 hit=640`
  - B：`prompt=433 hit=256`、`prompt=798 hit=384`、`prompt=905 hit=768`

### 2.2 共享同一个 context（不推荐）

两个进程同时对同一上下文 JSONL 运行“只回复 ONE / TWO”：

- 本次两者退出 0，JSONL 5 行且合法（两条 user 行，随后两条 assistant 行）。
- gish 没有文件锁；结果依赖时序，含工具调用时可能交错或产生悬空配对，因此只应使用独立 context 文件。

## 3. 递归调用 gish 派发子 agent

结构：parent → shell 调用 gish(child) → shell 调用 gish(grandchild)，三层各使用独立 JSONL，工作目录相同，子进程读取同一目录的配置（当前版本为 `gish.toml` 里的 `api_key`，无需在命令中传递密钥）。

- parent 退出 0，stdout 原样返回 `GRAND_OK`；总耗时 **7.17s**。
- 共 5 次 API 请求（grand 1 次、child 2 次、parent 2 次）；parent usage：`prompt=465 hit=256`、`prompt=633 hit=384`。
- 三个 context 文件均合法，child 的 tool result 包含 grand 的 stdout，parent 的 tool result 包含 child 的最终文本。
- 无递归深度限制或预算控制：每多一层都会增加请求与 token；模型也可能无意中循环调用，需要在 prompt 中明确限制子任务范围。

## 4. system prompt 是否应包含工具描述

对比两版 system prompt（API 请求都正常携带 `shell` 工具 schema）：**含工具描述**为旧模板（“You are gish, a terminal agent with one tool: shell. Each loop … calling no tool ends the run …”），**不含工具描述**为当前默认（“You are gish, a terminal assistant. Complete the user's request …”）。模型 `deepseek-flash`，`reasoning_effort=low`，4 个小任务各用两种提示词跑 4 次，共 32 次运行，逐个自动校验产物：

| 任务 | 内容（均要求完成后不再调用工具、只回复 DONE） |
|---|---|
| t1 重命名链 | 建 `sub/`、写 `sub/notes.txt` 两行、改名 `sub/final.txt` 并确认 |
| t2 统计聚合 | 读取 `a.txt`/`b.txt`/`c.txt`，写 `counts.txt`（`name=count`）与总行数 `total.txt` |
| t3 过滤求和 | 从混有非整数的 `data.txt` 提取整数行写 `fixed.txt`，总和写 `sum.txt` |
| t4 搜索清理 | 递归查找含 `needle` 的 `.txt` 相对路径写 `hits.txt`，删除 `obsolete.tmp` |

| 指标 | 含工具描述 | 不含工具描述 |
|---|---|---|
| 任务成功率 | 16/16 | 16/16 |
| 平均工具调用数 | 1.69 | 1.38 |
| 平均 assistant 轮数 | 2.69 | 2.38 |
| 工具执行错误（模型自纠） | 1 次（t1，仍成功） | 0 |
| 多 `tool_calls` 警告 | 0 | 0 |
| 平均耗时 | 2.7s | 2.4s |
| 平均 prompt / completion tokens | 2061 / 289 | 1500 / 226 |

结果：两种提示词下模型都立即使用 `shell` 工具，倾向把多步操作合并为 1–2 条 shell 命令（因此实际轮数通常为 2–3），均未出现“因提示词未提工具而不用工具”或幻觉式文本工具调用；成功率无差异，指标波动在单次运行随机性范围内（不含工具描述的均值更低主要因为抽样中多步轮数略少）。唯一失败检查来自校验脚本把 `a.txt=3` 误判（任务写的是 `name=count`，语义正确），修正后双方均全通过。

结论与建议：工具存在与否已由请求中的 `tools` schema 完整表达，system prompt 无需重复声明工具；默认模板保持工具无关的极简提示，既不影响工具调用行为，又避免 `--no-tools` 下提示词与请求矛盾，并减少每轮 prompt tokens。
