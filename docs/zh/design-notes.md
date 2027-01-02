# 设计参考与取舍

本文件是 gish 设计来源与“为什么”理由的唯一归宿；行为契约位于各专题文档（索引见 [README](README.md#文档索引)）。

## 参考来源

| 来源 | 借鉴的要点 |
|---|---|
| [microsoft/FreeHand](https://github.com/microsoft/FreeHand) | 极简 prompt、单一 shell 工具、模型自选超时、可编辑上下文文件、`max_turns`/输出截断默认值 |
| [earendil-works/pi](https://github.com/earendil-works/pi) | 模块化极简 system prompt、工具细节放在 schema、输出截断、可选 `maxTurns`（无默认上限）、自动上下文压缩 |
| OpenAI Chat Completions / DeepSeek 事实 | `reasoning_content` 回放要求，`usage` 缓存字段（含 OpenAI 嵌套形状），`tools`/`tool_calls` 格式；见 [SPEC.md：Provider](SPEC.md#9-provideropenai-兼容格式) 与 [context.md](context.md) |
| Persona Persistence Attacks 论文 | 模型修改自身持久身份文件的跨会话风险；gish 只提供 system 哈希可见性检查 |

## 主要取舍

| 设计点 | 选择与理由 | 契约 |
|---|---|---|
| 默认 system prompt | 与工具无关的极简段落：4 个任务 × 2 种提示词 × 4 次运行（32 次）均得 16/16，工具调用行为无差异；工具信息来自 `tools` schema，避免 `--no-tools` 下的提示词矛盾并节省 token | [context.md](context.md) |
| 工具与超时 | 只保留通用的 `shell`，`timeout_s` 由模型提供：固定的短超时容易诱发轮询，而 shell 能完成所有读、写、执行；`-nt/--no-tools` 可完全关闭工具 | [shell.md](shell.md) |
| shell 信息与环境 | 工具描述包含 `Current shell: <path> (<type>).` 并写回路径：模型首轮即知道 shell，前缀稳定以命中缓存；不注入 cwd（否则会随目录变化而影响缓存命中），模型可自行查询 | [shell.md](shell.md)、[config.md](config.md) |
| 上下文与修复 | 单一可编辑 JSONL（API 原生消息形式）；加载时只删除确定不可用的内容且 `[repair]` 可关闭：避免误删数据；编辑上下文不属于模型主循环；system 哈希只警告（可见性而非沙箱） | [context.md](context.md) |
| 每轮重载 | 每轮重载 JSONL 让 `reasoning_content`/`tool_calls` 往返真实得到检验，并与手工编辑同步 | [architecture.md](architecture.md) |
| 输出截断 | 中间截断同时保留开头和末尾错误；完整输出保存到临时文件；阈值可通过 `[runtime] max_tool_result_chars` 配置（默认 20000 字符，`0` 关闭）；不做 ANSI/二进制清理以保持极简 | [shell.md](shell.md) |
| 轮数上限 | 较大的有限默认值（`max_turns = 1024`）拦住失控循环与意外的请求洪流，同时不影响正常任务；`0` 选择无限；不维护价格表做成本限制——用户从 JSON `usage` 计算成本 | [config.md](config.md)、[json.md](json.md) |
| 自动压缩/记忆 | 不内置：避免隐藏状态变更与不可预测性；依赖单条结果截断与手工编辑上下文 | — |
| stdout/stderr 与颜色 | stdout 只承载请求的内容（可管道、实时纯文本）；诊断全部走 stderr 并按严重级着色；推理用暗色，工具结果用更深的暗灰以便区分；颜色无第三方依赖，默认按流 TTY 探测，Windows 上尝试启用 VT | [cli.md](cli.md)、[style.rs](../../src/style.rs) |
| 结构化输出 | `--format json` 直接复用 OpenAI 原生 message/usage 字段，去掉自定义信封；结束时输出单个对象，错误保留在 stdout 之外；JSON 从不流式，因为单个 JSON 对象必须一次完整打印 | [json.md](json.md) |
| 流式 | 同步阻塞 SSE 读取（`ureq`，无 async/tokio），仅纯文本（JSON 需要缓冲），不请求 `stream_options`/usage（JSON 专属特性），工具调用缓冲到流结束，JSON 响应回退，中断时 stdout 可能不完整且绝不追加部分消息；增量输出是纯文本的职责 | [cli.md](cli.md)、[limitations.md](limitations.md) |
| provider 适配 | `[provider]` 扁平透传 + 额外 `headers` + 未知字段保留（message/tool-call/function 层的 `#[serde(flatten)] extra`）无需改代码或增加依赖即可适配厂商开关；厂商片段位于 `templates/providers/`，是文档而非代码预设 | [config.md](config.md)、[context.md](context.md)、[templates/providers/](../../templates/providers/) |
| 无内置厂商默认值 | `base_url`/`model` 必填；gish 不绑定任何厂商；`--init` 让必要的 `[provider]` 字段生效且为空，其他默认值保持显式；没有 `preset` 表（模板是文档） | [config.md](config.md) |
| 手写配置解析器 | 不引入 TOML crate：小巧可预测的单行子集（字符串/布尔/数字/数组/内联表）让依赖保持最少；不支持的语法带行号报错 | [config.md](config.md) |
| 配置分层 | 逐键继承、浅层映射替换、空字符串表示“未设置”、布尔/`max_turns=0` 可覆盖、无删除语法：分层可预测且不需要 null 哨兵；`--print-request`/`--dry-run` 暴露合并结果 | [config.md](config.md) |
| 配置与密钥 | 四张表按归属分组；不提供 `--api-key`，让 key 不进入 shell 历史；配置遵循 XDG；`api_key` 默认混淆写回，减少明文泄露与跨机复用（并非加密） | [config.md](config.md) |
| 预览 | `--print-request`（当前上下文）与 `--dry-run`（包含输入的首个请求）共用真实请求构造器，从不写文件/发请求；分开的命令让只读规划更明确，不必在一个参数上叠加过多含义 | [cli.md](cli.md) |
| 纯请求组装 + 输出接收器 | `build_request_body`/`prepare` 是纯函数，由发送与预览共用；`RunOutput` 把输出模式/流式状态与循环隔离，使新的输出特性不必在 agent 循环中分支 | [architecture.md](architecture.md) |
| 追加与原子重写 | 追加使用 `OpenOptions::append + sync_all`（避免 Windows 重命名文件锁问题）；修复/配置写回使用临时文件 + 重命名；读取线程把 stdout/stderr 合并到同一 channel，并使用 200 ms 排空超时，避免后台孙进程卡住 gish | [architecture.md](architecture.md) |
| CLI 管道 | `-nt` 在 argh 解析前映射为 `--no-tools`（短选项只支持单字符）；成对的开关参数（`--stream`/`--no-stream`、`--thinking-output`/`--no-thinking-output`、`--metadata-output`/`--no-metadata-output`、`--tools`/`--no-tools`）提供 CLI 三态覆盖，使配置布尔值可以双向覆盖；冲突的参数对是用法错误；用法错误只显示一行提示，而不是倾倒完整帮助 | [cli.md](cli.md) |
| 无信号处理 | 不依赖 `ctrlc`/`libc`，没有清理钩子；Ctrl+C 依赖操作系统默认行为并记录其后果；加优雅中断会需要新依赖/FFI 和平台相关测试 | [limitations.md](limitations.md#中断ctrlc--sigint) |

## 未采用

- **FreeHand 的可编辑 transcript / 图片插入 / 每轮 footer**：让模型编辑上下文有自修改风险；常驻 footer 占用输入，因此输出改为可选。
- **pi 的多工具、skills、project trust、自动压缩**：保持工具集与依赖最小；由 shell 或手动编辑上下文替代。
- **Anthropic/Responses 协议特性、多 provider 抽象、预设表与 `max_cost_usd`**：只实现 OpenAI Chat Completions；价格表易过时；provider 适配保持在配置层（透传 + 模板）。
- **异步运行时 / 流式 JSON / 优雅信号处理**：同步 `ureq` 与仅文本流式足以覆盖一次性 CLI 模型；JSON 必须是单个对象；信号处理器会引入依赖/FFI，违背最小依赖原则。
