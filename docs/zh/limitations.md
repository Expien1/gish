# 已知边界与注意事项

已知边界、注意事项与说明。本文只列出**限制**；行为契约位于 [README](../../README.md#documentation-index) 中索引的各专题文档：[cli.md](cli.md)、[config.md](config.md)、[context.md](context.md)、[shell.md](shell.md)、[json.md](json.md)。

## 中断（Ctrl+C / SIGINT）

gish **不安装任何信号处理器**（不依赖 `ctrlc`/`libc`，没有清理钩子），因此 Ctrl+C 按操作系统默认动作立即终止进程。退出状态是 shell 通常的信号退出（Unix 130 = 128+SIGINT；Windows `STATUS_CONTROL_C_EXIT` / 0xC000013A）；gish 不打印自己的取消消息。

- **不会持久化半条消息**：assistant 消息只在完整响应之后才追加；在请求期间（流式或非流式）按 Ctrl+C，当前轮不会写入。之前已完成的轮次以及已追加的 user 输入（`--input`/位置参数/stdin 运行）会留在磁盘上。无输入重新运行 `gish` 会从这条待处理 user 消息继续；再次传入相同输入会追加重复的 user 消息。
- **非流式**：等待响应期间当前轮什么都还没打印（更早轮次的 `--tool-output`/`--thinking-output` 输出会保留）。如果在写入中途被中断，上下文行可能格式损坏；默认的 `[repair] invalid_lines = true` 会在下次加载时删除它（关闭修复则变成错误）。原子重写路径（上下文修复、配置写回）使用临时文件 + 重命名，因此中断可能留下 `.tmp` 文件，但绝不会留下写了一半的文件。
- **流式**：已经打印到 stdout 的文本/推理增量会保留（不会补结尾换行）；流不会收尾，也不会追加 assistant 消息。如果在带颜色打印推理时按 Ctrl+C，DIM ANSI 序列永远不会被重置，终端可能一直保持暗色，直到另一条命令重置它（`reset`）。
- **在 shell 工具调用期间（Unix）**：每条命令在独立的进程组中运行（`process_group(0)`），以便超时可以杀死整棵树。终端 Ctrl+C 只会到达 gish 的进程组，因此**子命令会在后台继续运行**（例如 `sleep 300` 仍会存活；服务器继续占用端口）。在 Windows 上子进程共享控制台，通常也会收到 Ctrl+C，但孙进程不保证。
- 没有沙箱/回滚：更早轮次中已经发生的 shell 副作用不会因中断而撤销。

## 安全与信任边界

- 模型可以运行任意 shell 命令，包括修改上下文文件本身；system 哈希检查只在运行结束时于 stderr 警告——它不阻止也不还原，而且没有沙箱或审批流。
- 完整上下文历史会发送给所配置的 API；不要在其中放置敏感数据。
- API key 位于 `gish.toml`：限制文件权限并加入 `.gitignore`；不读取 `DEEPSEEK_API_KEY` 等环境变量。
- `api_key` 混淆**不是加密**（格式/恢复见 [config.md](config.md#api_key-混淆)）：同一台机器上能读取 `machine_id` 的任何人都可以还原；换机器或重装后解密失败，必须重新输入明文 key。设置 `[runtime] obfuscate_api_key = false` 只禁用自动写回，不能解密已有密文。
- 未签名/未公证的 Windows/macOS 发布二进制可能被操作系统拦截（见 [publishing.md](publishing.md)）。

## 功能边界（不支持）

- **流式**仅限纯文本；JSON/JSONL 输出是缓冲的，并与流式互斥。工具调用参数缓冲到流结束，且只运行第一个工具调用；流式请求不带 `stream_options`/usage，因此流式模式下没有 usage 汇总。厂商 SSE 差异（`[DONE]` 可能缺失、注释式保活、未知 delta 字段按启发式合并——字符串拼接、数组扩展、对象浅合并、其他值后者胜、`Content-Type` JSON 回退）做了防御性处理，但未针对每个厂商验证。中断的流可能在 stdout 留下部分文本、退出 1，且绝不追加部分 assistant 消息；工具调用轮次中的中间 `content` 在流式模式下到达即打印（非流式模式抑制）。
- **没有并行工具调用**：当模型返回多个 `tool_calls` 时，只运行第一个，其余忽略并在 stderr 警告。
- **`--no-save` / `[runtime] save_context = false`**：上下文文件只读取一次、从不写入（不追加输入/模型消息，不做修复写回），因此后续轮次看不到模型在运行期间通过 shell 对上下文文件的编辑，下一次运行从不变的文件开始。配置侧写回（api_key 混淆、shell 路径）仍然发生。
- **没有自动上下文压缩**：长会话需要手动编辑 JSONL 或缩短历史；`max_turns`（默认 1024）只是轮数上限。
- **没有多 provider 抽象 / 协议翻译**：只支持 OpenAI Chat Completions 线上格式（不支持 Anthropic Messages / Gemini 原生 / Responses API）。厂商特有的请求体字段通过 `[provider]` 透传和额外 `headers` 处理；只测试了 DeepSeek——请使用 `templates/providers/` 按厂商核对端点路径、模型名称和思考开关（每个文件链接官方文档与验证日期；模板是文档而非代码，可能过时）。
- **没有请求签名认证**：URL query string（`?key=`、`?api-version=`）可以放在 `base_url` 或完整的 `endpoint` 上，但签名方案（AWS SigV4）无法通过透传表达。`Authorization`/`Content-Type` 请求头和 `messages`/`tools`/`tool_choice`/`stream` 请求体键不能被用户配置覆盖。
- **配置限制**：透传键原样发送（gish 会静默接受拼写错误；厂商可能忽略它）；没有 JSON `null`，没有在上层配置中删除继承键的方法，嵌套对象跨层整体替换；解析器只支持单行 TOML 子集（不支持单引号/多行字符串、日期、`nan`/`inf`、点号键、嵌套 section、重复键）。`base_url`/`model` 没有内置厂商默认值。用 `--print-request`/`--dry-run` 检查请求。
- **预览仅限首轮**：`--print-request`（当前上下文，无输入）与 `--dry-run`（包含输入的首个请求，不写文件/不联网）无法模拟后续轮次；`--dry-run` 忽略 `[output]` 设置。
- **没有会话数据库/恢复、没有 TUI、没有成本/预算控制**（在外部用 JSON usage 计算）、**没有自动加载 AGENTS.md/SYSTEM.md**、**没有内置扩展机制**。
- **没有沙箱/权限审批；没有递归深度或 token 预算**：模型可以经 shell 递归调用 gish，每层都会增加请求和成本；请在提示词中限定子任务范围。
- **没有并发锁**：同一上下文文件上的并发运行没有文件锁，结果不保证；多个 agent 必须使用独立的上下文文件与工作目录。
- **临时文件不清理**：超过截断限制的完整 shell 输出会写入系统临时文件，其路径返回给模型；gish 从不删除这些文件。
- **常量是代码常量**：`DEFAULT_TIMEOUT_S=600`、`MAX_TIMEOUT_S=3600`、provider 全局 HTTP 超时 600s、工具 schema（工具结果截断可通过 `[runtime] max_tool_result_chars` 配置）。
- **平台覆盖**：Linux/macOS 代码路径已实现，但本仓库在 Windows（Git Bash + PowerShell 5.1/7+）上测试；请在其他平台运行 `cargo test` 验证。
