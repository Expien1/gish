# 设计参考与取舍说明

本文件只记录 gish 的设计来源与取舍理由（“为什么”）；具体行为契约见各专题文档，索引见 [README](../README.md#文档索引)。

## 参考来源

| 来源 | 借鉴的要点 |
|---|---|
| [microsoft/FreeHand](https://github.com/microsoft/FreeHand) | 极简 prompt、单一 shell 工具、模型自定超时、可编辑上下文文件、`max_turns`/输出截断等默认值 |
| [earendil-works/pi](https://github.com/earendil-works/pi) | 模块化极简 system prompt、工具细节放 schema、输出截断、`maxTurns` 可选（无默认上限）、自动上下文压缩 |
| OpenAI Chat Completions / DeepSeek 事实 | `reasoning_content` 回传要求、`usage` 缓存字段（含 OpenAI 嵌套形状）、`tools`/`tool_calls` 格式，见 [SPEC.md：Provider](SPEC.md#9-provideropenai-兼容格式) 与 [context.md](context.md) |
| Persona Persistence Attacks 论文 | 持久化身份文件被模型修改的跨 session 风险；gish 只做 system 哈希可见性检查 |

## 主要取舍

| 设计点 | 选择与理由 | 契约所在 |
|---|---|---|
| 默认 system prompt | 工具无关的极简单段：4 个任务、两种提示词各 4 次（32 次运行）实测成功率均 16/16，工具调用行为无差异；工具信息由 `tools` schema 表达，避免 `--no-tools` 下提示词矛盾并减少 token | [context.md](context.md) |
| 工具与超时 | 只保留通用 `shell`，`timeout_s` 由模型按任务填写：固定短超时易诱发轮询，读写执行都可由 shell 完成；`-nt/--no-tools` 可完全关闭 | [shell.md](shell.md) |
| shell 信息与环境 | 工具 description 附 `Current shell: <路径> (<类型>).` 并写回配置：模型首轮无需试错，且前缀稳定不破坏缓存；不注入 cwd（会随目录变化降低缓存命中），由模型自行查询 | [shell.md](shell.md)、[config.md](config.md) |
| 上下文与修复 | 单一可编辑 JSONL（API 原生 message 形态）；加载时只删除确定不可用内容并允许 `[repair]` 关闭：避免误删数据；不把“模型编辑上下文”作为主流程；system 哈希只警告（可见性而非沙箱） | [context.md](context.md) |
| 输出截断 | 中间截断同时保留开头与末尾错误，完整输出存临时文件；不做 ANSI/二进制清洗与可配置阈值以保持简洁 | [shell.md](shell.md) |
| 轮数上限 | 默认无限（固定小上限会截断复杂任务），正整数可作无人值守保护；不维护计费表做成本上限，成本由用户用 JSON `usage` 统计 | [config.md](config.md)、[json.md](json.md) |
| 自动压缩/记忆 | 不内置：避免隐藏状态变更与不可预期性；依赖单条输出截断与用户手工编辑 | — |
| stdout/stderr 与颜色 | stdout 只输出用户选择的内容（可管道、实时纯文本）；诊断全走 stderr 并按严重级着色；颜色无第三方依赖，默认按流 TTY 自动判断，Windows 尝试启用 VT | [cli.md](cli.md) |
| 结构化输出 | `-j/--json` 直接复用 OpenAI 原生 message/usage 字段，去掉自造信封；结束时输出单对象，错误不污染 stdout | [json.md](json.md) |
| 配置与密钥 | 四表按归属拆分；不提供 `--api-key` 避免进 shell 历史；配置遵循 XDG；`api_key` 默认混淆写回以降低明文泄露与跨机复用风险（非加密） | [config.md](config.md) |

## 未采用

- **FreeHand 的 editable transcript/图片插入/每轮 footer**：模型改上下文有自修改风险；footer 常驻占用输入，改为可选输出。
- **pi 的多工具、skills、project trust、自动 compaction**：坚持最小工具集与最小依赖，由 shell 或用户编辑上下文替代。
- **Anthropic/Responses 协议特性与 `max_cost_usd`**：只实现 OpenAI Chat Completions 兼容格式；计费表易过时。
