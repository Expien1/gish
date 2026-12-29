# 设计参考与取舍说明

本文件记录 gish 在设计中参考了哪些项目/研究，具体采用了什么、改了什么、为什么，以及刻意不采用的部分。功能契约仍以 [SPEC.md](SPEC.md) 与各专题文档为准。

## 参考来源

| 来源 | 关注点 |
|---|---|
| [microsoft/FreeHand](https://github.com/microsoft/FreeHand) | 极简 prompt（`src/freehand/prompt.md`，约 200 词）、单一 shell 工具、模型自定超时、上下文文件、`max_turns`/输出截断等默认值（`src/freehand/runtime/agent.py`、`docs/config.md`、`docs/usage.md`） |
| [earendil-works/pi](https://github.com/earendil-works/pi) | 模块化极简 system prompt（`packages/coding-agent/src/core/system-prompt.ts`）、工具细节放 schema、输出截断（`core/tools/truncate.ts`、`core/bash-executor.ts`）、`maxTurns` 在 durable 层为可选（无默认上限）、自动上下文压缩（`settings-defaults.ts`） |
| OpenAI Chat Completions / DeepSeek 事实 | `reasoning_content` 回传要求、`usage` 顶层缓存字段、`tools`/`tool_calls` 格式；这些是协议事实而非设计偏好，见 [SPEC.md](SPEC.md) §4.3/§9/§16 |
| Persona Persistence Attacks 论文 | 持久化身份文件被模型修改的跨 session 风险；gish 据此只做 system 哈希可见性检查（[SPEC.md](SPEC.md) §11） |

## 逐项参考与决策

| 设计点 | 参考对象 | gish 的做法 | 为什么 |
|---|---|---|---|
| 默认 system prompt | FreeHand 的“只描述运行时、不规定工作流”+ pi 的简短 preamble 与简洁要求 | 单段 ~52 词：身份 + 唯一工具 + 循环/结束/输出机制 + 准确高效 + 简洁；`--init` 写入 `INIT_SYSTEM_PROMPT` | 运行时事实是模型必须知道的；工作流、小命令、澄清/验证规则交给模型判断，减少对强模型的束缚和 token 开销 |
| 工具数量与参数 | FreeHand 单一 `bash(command, timeout_s?)`；gish SPEC 原本就要求唯一 `shell` 工具 | 唯一 `shell`，参数 `command` + 可选 `timeout_s`（秒，默认 600，上限 3600），工具 schema 硬编码 | 让模型按任务自定执行时长，避免固定短超时诱发的轮询/重复调用；只读/写/执行都走通用 shell，不堆专门工具 |
| 工具解释里的 shell 信息 | FreeHand 在首条消息注入环境（含 shell）；pi 在 system prompt 放 `<cwd>`；gish 自己的实测（模型误写 bash 语法→PowerShell 报错后改对） | 动态工具 description 附 `Current shell: <绝对路径> (<类型>).`；自动探测后把绝对路径写回 `gish.toml` 的 `[gish] shell` | 模型第一轮就知道真实 shell，无需靠报错试错；写回配置使工具 description 稳定、不破坏前缀缓存；不在 description 堆语法提示 |
| 工作目录 | FreeHand 首条消息环境块含 cwd/OS/shell/date/git root；pi 用独立 `<cwd>` section（反斜杠转 `/`） | 目前工具 description 只说明 `Working directory inherits gish's cwd.`，不注入绝对路径；模型可 `pwd`/`Get-Location` 自行查询 | 保持工具前缀跨目录稳定与实现简单；若注入绝对 cwd 会使 tools 前缀随目录变化而降低缓存命中，详见 [guide.md](guide.md) |
| 上下文文件与编辑 | FreeHand 暴露可编辑 transcript，鼓励模型管理上下文；gish SPEC 要求纯文本 `gish.jsonl`、用户可编辑 | 保留 `gish.jsonl` 为唯一持久状态；加载时自动修复缺失配对的 tool_calls/tool；system 哈希检查只警告 | 用户拥有上下文；自动修复让手工删行后仍可继续；不把“让模型编辑上下文”作为主流程，以降低自修改/Persona Persistence 风险并保持行为可控 |
| 大输出截断 | FreeHand `tool_output_max_chars` 默认 40k 字符、中间截断、完整文件存 `log/outputs/`；pi 默认 2000 行 / 50KB、尾部截断（`truncateTail`）、剥离 ANSI/二进制、完整写临时 `.log` | 100,000 字符中间截断（前/后各 50k），标记 `\n[gish: output truncated, middle omitted]\n`，完整输出写临时文件并在 tool result 附路径；`--json` 的 `tool_results[].output` 内嵌完整输出 | 中间截断同时保留开头与末尾错误；完整输出可查；暂不做 ANSI/二进制清洗与可配置阈值以保持依赖/代码最小；`--json` 补足全量输出 |
| 轮数上限 | FreeHand headless 默认 `max_turns=1000`、交互默认 `null`（无上限）、可配置 `max_cost_usd`；pi coding-agent 无固定轮数默认上限，durable 层可选 `maxTurns`（未设=无限制） | `[gish] max_turns`：默认 `0`（无上限），正整数为上限；达到时退出码 3 / JSON `error.type=max_turns`，已产生的上下文与工具结果保留 | 16 轮硬上限对复杂任务太小；默认放开由模型/用户控制，同时保留可选硬保护防无人值守死循环；gish 无定价表成本上限，不做 `max_cost_usd` |
| 上下文压缩/记忆整理 | pi 默认开启自动压缩（reserveTokens 16384 / keepRecentTokens 20000）；FreeHand 可编辑 transcript，模型自行裁剪 | 不内置自动压缩；依赖单条工具输出截断、用户手工编辑 `gish.jsonl`、可选的 `max_turns` | 自动压缩是隐藏状态变更、增加复杂度与不可预期性；gish 以最小依赖和用户可见的纯文本状态为优先，代价是超长会话需用户自行精简 |
| 诊断输出 | FreeHand 每轮状态行给模型看；gish 自选 | `-v` 统一 `word=value`（合并 tokens/cache、时间带 `s`）、`--show-tool-calls`/`--show-tool-results` 独立控制；全部写 stderr | 保持 stdout 只输出最终文本可被管道消费；把用量/工具详情做成可选开关而不是每轮常驻 footer，减少对模型上下文的干扰 |
| 结构化输出 | 用户要求“尽量通用、直接接触 API”，非直接抄某个项目 | `-j/--json`：`content`、`responses`（API 原始响应）、`messages`（仅本轮新增 OpenAI 消息）、`tool_results`（完整输出）、`error` | 用 API 原生字段而不是 gish 自定义信封，用户可直接用熟悉的 OpenAI 结构；保留完整工具输出；错误仍输出合法 JSON 与真实退出码 |
| 配置与密钥 | gish 自身需求 + XDG 习惯；参考项目有各自的全局配置/密钥存储，但 gish 选择更直接 | `gish.toml` 分 `[provider]`/`[gish]` 两表；`-f/--config` 指定文件；API key 只在配置中；自动探测 shell 写回绝对路径；`--init` 填 `[gish]` 默认、注释 `[provider]` 选项 | 配置项按归属分层；不引入 `--api-key` 避免密钥进入 shell 历史；项目配置可随仓库工作，全局配置遵循 `$XDG_CONFIG_HOME/gish/config.toml` 或 `~/.config/gish/config.toml` |

## 刻意不采用的部分

- **FreeHand 的 editable transcript / 图片插入 / 每轮 footer**：gish 上下文由用户掌控，模型改上下文有自修改风险；footer 常驻会占用模型输入，gish 改为可选 stderr/JSON。
- **pi 的多工具（read/edit/write/grep/...）、skills、project trust、自动 compaction**：gish v1 坚持单一 `shell` 工具与最小模块/依赖；这些能力由 shell 命令或用户编辑上下文替代。
- **FreeHand 的 `max_cost_usd` 与计费表**：需要维护价格表且易过时；gish 提供 usage/缓存统计与 `--json` 原始 usage，由外部计算成本。
- **Anthropic/Responses 协议特性**：gish 只实现 OpenAI Chat Completions 兼容格式（DeepSeek 首要），不传 `thinking` 等非本协议字段。

## 相关文档

- 系统提示词与循环：[architecture.md](architecture.md)、[context.md](context.md)
- Shell 契约/解析/截断：[shell.md](shell.md)
- 配置与模板：[config.md](config.md)
- 输出与 JSON：[cli.md](cli.md)、[json.md](json.md)
