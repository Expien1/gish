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

> 备注：以上悬空结构实验在自动修复功能加入之前执行，当时由 provider 返回 400。现在 `context::load` 会在加载时自动删除缺失配对的另一半并原子写回文件（警告示例见 [context.md](context.md#工具调用配对的自动修复)）。实测复验：副本 `ctx-dangling-tool.jsonl` 自动删除孤儿 tool 后继续运行，退出 0；`ctx-missing-tool.jsonl` 自动删除孤立 assistant tool-call 后文件被修复。修复后目录中删除失败整对继续任务的行为保持不变。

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
