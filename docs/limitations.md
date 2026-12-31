# 已知边界与注意事项

本文列出 gish 的已知边界、注意事项与说明（参考清单）；具体契约见各专题文档（索引见 [README](../README.md#文档索引)）。

## 安全与信任边界

- 模型可执行任意 shell 命令，包括修改上下文文件本身；system 哈希检查只在结束时 stderr 警告，不阻止、不还原、不做沙箱或审批流。
- 上下文历史会全部发送给所配置的 API，不要放入不希望外传的敏感信息。
- API key 存在 `gish.toml`：注意文件权限并加入 `.gitignore`；不读取 `DEEPSEEK_API_KEY` 等环境变量。
- `api_key` 混淆**不是加密**：同一台机器上能读取 `machine_id` 的人可以还原；换机/重装后无法解密，需要把明文 key 重新填回配置（设 `[runtime] obfuscate_api_key = false` 只关闭自动写回，不能解密已有密文）。前缀非法退出 2；换机后若碰巧解出有效 UTF-8 乱码，表现可能只是 API 返回 401（退出 4）。显式 `--obfuscate-key` 在 `machine_id` 失败时退出 2，运行时则警告并保持明文。
- Windows/macOS 发布二进制如未做代码签名/公证，系统可能拦截（见 `docs/publishing.md`）。

## 功能边界（当前不支持）

- 不做流式输出（长响应期间无中间进度）；不提供实时事件流 JSON。
- 不支持并行工具调用：模型返回多个 `tool_calls` 时只执行第一个，其余忽略并 stderr 警告。
- 不做自动上下文压缩：超长会话需用户手工编辑 JSONL 或缩短历史；`max_turns` 只是可选的轮数上限。
- 无 session 数据库/恢复、无 TUI、无多 provider 抽象层、无成本/预算控制（可用 JSON usage 外部统计）、无 AGENTS.md/SYSTEM.md 自动加载。
- 无沙箱/权限审批；无递归深度或 token 预算限制——模型可经 shell 递归调用 gish，每层都会增加请求和费用，需要在 prompt 中限定子任务范围。
- 同一上下文文件并发运行没有文件锁，结果不保证；多个 agent 必须各用独立上下文文件与工作目录。
- 不支持 Anthropic/Responses 等非 OpenAI Chat Completions 协议字段（如 `thinking`）；仅实测 DeepSeek，切换其它 OpenAI 兼容厂商需自行确认认证方式、端点路径、`max_tokens` 命名与 `reasoning_effort` 支持。
- 超时/截断/HTTP 超时等常量（`DEFAULT_TIMEOUT_S=600`、`MAX_TIMEOUT_S=3600`、`OUTPUT_MAX_CHARS=100_000`、provider 请求全局超时 600s）为代码常量，不通过配置暴露。
- Linux/macOS 代码路径已实现但本仓库在 Windows（Git Bash + PowerShell 5.1/7+）上测试；需要对应平台 `cargo test` 验证。

## 工具与循环行为

- 工具禁用（`-nt/--no-tools` 或 `enable_tools=false`）时请求不带 `tools`/`tool_choice`，循环一轮结束；若服务端仍返回 `tool_calls` 会被警告并忽略；若上下文含旧 `tool`/`tool_calls` 消息会启动时警告（不改文件，部分服务端可能拒绝）。
- `max_turns` 默认 `0` = 无限；达到正整数上限时不再请求，stderr 打印最后 tool result 前 500 字符摘要与警告，退出 3；JSON 模式输出已收集的 messages/usage，不追加最终 assistant 文本。
- 每个 shell 命令独立进程：工作目录继承 gish 的 cwd（`cd` 不持久化）、环境变量继承 gish 进程、stdin 指向空设备；非零退出码是正常结果交给模型判断，仅参数校验（如 `timeout_s` 越界）或 spawn 失败才返回错误 tool result。
- shell 输出超过 100,000 字符时按字符中间截断（前/后各 50,000），完整输出存系统临时目录文件（路径附在 tool result）；临时文件不会自动清理。
- 工具执行失败（非零退出、非法 arguments、spawn 失败）属于模型可见的 tool 结果（stdout 暗色；错误文本 `gish: ...` + `[exit: -1]`），不是 gish 的 stderr 诊断错误。
- 运行期间模型通过 shell 修改 system 时，只在结束时 stderr 警告，下一次运行会使用修改后的 system。

## 上下文 JSONL 与修复

- 第一行必须是合法 `role:"system"` 消息；首行缺失/非法/不是 system 报错退出 1，不修改文件；上下文文件不存在且未 `--init` 报错退出 2。
- 非第一行 `system` 被忽略并警告（不删文件行）；空行忽略；未知 `role` 不修复、原样发 API（API 拒绝则退出 4）。
- 默认（`[repair]` 均 true）加载时自动删除：首行后的非法 JSON 行、孤儿 `tool` 消息、缺失配对的 `tool_call`（部分匹配保留成对项；assistant 无 tool_calls 后有文本保留为纯文本，否则删行），并原子写回、stderr 逐条警告；未改动行保留原文本。
- 关闭某项修复时加载阶段报错退出 1（注明行号与 `repair.<name> is false`），不修改文件、不请求 API。
- 手工编辑建议整对删除 `assistant(tool_calls)` 与对应 `tool` 消息；只删一半会被修复（或关闭修复时报错）。实测 DeepSeek 当前接受历史缺少 `reasoning_content`，但 gish 仍始终保存并回传。
- `reasoning_content` 在思考模式 + tools 的请求中必须完整回传，否则 DeepSeek 可能 HTTP 400。
- 追加消息使用 append + sync；若原文件末尾没有换行会先补换行。

## CLI / 输入 / 配置注意事项

- 位置参数或 `--input` 的值若是当前已存在的文件路径则读取文件全文，否则按字面文本；想发恰好等于现有文件名的字面文本请用管道 stdin 或手工追加 JSONL。
- 一次运行只接受一种输入来源（`--input`、位置参数、管道 stdin）；同时提供退出 2；空 stdin 不算输入。
- 无任何输入时：若末尾是 `user` 则运行，否则 stderr 提示无待处理输入并退出 0（不要求 `api_key`；JSON 模式输出 `{"messages":[]}`，metadata 时 `usage:null`）。
- 缺少 `api_key` 时退出 2、不发起网络请求；新输入路径在追加 user 前检查，待处理输入路径会先加载上下文（可能触发 `[repair]` 修复）再检查。
- 选项可写在消息前后；消息以 `-` 开头时用 `--` 结束解析；`-nt` 会被映射为 `--no-tools`。
- 动作参数冲突（退出 2，不创建/修改文件）：`--init` 不能与 `--input`/`--json`/`--version`/`--obfuscate-key`/`--show-*`/`--no-tools` 同用；`--obfuscate-key` 不能与 `--init`/`--version`/`--input`/`--json`/`--show-*`/`--no-tools`/位置参数同用；`--json` 不能与 `--init`/`--version`/`--obfuscate-key` 同用。
- `--init`：上下文已存在退出 2；配置模板已存在保留原文件并警告（退出 0）；system 提示词来自位置参数（已存在文件读全文，否则字面文本，多个参数空格连接）或 stdin（空 stdin 忽略），两者同时给出退出 2；都未给用默认提示词。
- 写回 shell 路径/混淆 `api_key` 时只替换对应行并保留其它内容与注释；写回失败仅 stderr 警告并继续（显式 `--obfuscate-key` 写回失败退出 1）。没有配置文件来源时 shell 路径不会写回。
- 配置未知 section/key、非法值退出 2；`--config` 指定文件必须存在且合法；未给 `-f` 时按“内置默认 → 用户配置 → 最近项目 `gish.toml`（向上到 git 根）”逐级覆盖；旧 `.gish.toml` 不再识别。
- `[output] metadata` 或 `--show-metadata` 配纯文本输出报错退出 2；`--json` 错误也只写 stderr；JSON stdout 永不着色。
- `--show-tools call_only` 在工具参数解析失败时输出原始 arguments（青色，归类工具调用内容）。
- `--obfuscate-key` 忽略 `[runtime] obfuscate_api_key = false`（显式动作）；已混淆则校验本机可解密后保持不变。
- 配置模板中 `[provider]` 字段默认注释只有 `# api_key` 占位；`--init` 探测的 shell 路径在探测失败时模板中为空字符串。
- 上下文修复/配置写回/无待处理输入等提示语义与颜色分级见 `docs/cli.md`。
