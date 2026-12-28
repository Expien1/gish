# 配置

需求依据见 [SPEC.md](./SPEC.md) §6。

## 配置文件来源

1. 给出 `--config <path>`（`-f`）时：使用**内置默认值 + 该文件**；不再读取默认 `gish.toml` 或用户级配置。文件必须存在且合法。
2. 未给出 `--config` 时，从低到高叠加：
   - 内置默认值：`base_url = "https://api.deepseek.com"`，`model = "deepseek-flash"`
   - 用户级 `$XDG_CONFIG_HOME/gish/config.toml`，否则 `~/.config/gish/config.toml`（Windows 回退 `%USERPROFILE%\.config\gish\config.toml`）
   - 项目级 `gish.toml`：从 cwd 向上查找，遇到包含 `.git` 的目录（检查该目录后停止）或文件系统根为止

逐级覆盖：上层出现的字段覆盖下层，未出现的字段继承下层；缺失的配置文件静默忽略，语法错误或非法值以退出码 2 报错。旧文件名 `.gish.toml` 不再被识别。

## 字段

```toml
api_key = "sk-..."            # 实际运行 agent 时必填；空字符串/缺失 -> 退出 2：gish: api_key not set in config
base_url = "https://api.deepseek.com"
model = "deepseek-flash"
reasoning_effort = "high"     # 可选：minimal|low|medium|high|xhigh|max|ultra
max_tokens = 4096             # 可选：单次回复 completion token 上限，正整数；不填不传
verbose = false               # 可选：true 时每轮在 stderr 打印 usage/缓存统计（等价于 -v）
```

- `api_key`：仅从配置文件读取，**不使用环境变量**；不会写入 stdout、JSONL 或日志。
- `reasoning_effort` 可选；不填则请求中不携带该字段，使用厂商默认。
- `max_tokens` 可选；用于限制单轮输出成本，不填则使用厂商默认（请求体不携带该字段）。
- `verbose` 可选；`-v/--verbose` 与配置为逻辑或（任一个为 true 即开启）。
- 想使用不同模型/端点：分别准备两个配置文件，以 `--config` 选择，例如 `gish -f pro.toml "任务"`。
- 解析器支持 `key = "字符串"` / `true|false` / 正整数、`#` 注释、空行与基本转义；未知 key 报错。
- 配置文件包含密钥：建议将 `gish.toml` 加入 `.gitignore`，不要把真实 key 提交到版本库。
- `gish --init` 会在缺失时生成带注释的 `gish.toml` 模板（模板中 `api_key = ""` 表示未配置，运行时会提示 `api_key not set in config`；已有配置文件不会被覆盖）。若 `--init` 同时给了 `-f <path>`，模板写到该路径。

## 模型相关配置：为什么加这些、为什么不加那些

已支持：

| 字段 | 为什么值得配置 |
|---|---|
| `base_url` | 切换兼容端点/代理/本地网关，不重新编译二进制 |
| `model` | 不同任务用不同模型（如 flash vs pro）；通过多份配置文件切换，无需 `--model` |
| `api_key` | 密钥随配置走，不同配置可用不同账号/额度 |
| `reasoning_effort` | DeepSeek 思考模式的实际推理强度，直接影响质量/延迟/token 成本；留空用厂商默认 |
| `max_tokens` | 硬性限制单次输出 token，防止长输出或跑偏时成本失控；代价是过小可能截断答案 |
| `verbose`（运行期） | 观察 usage 与缓存命中率，用于调优成本和排查问题；放在配置里可让某项目默认开启 |

暂不支持，以及原因：

- `temperature` / `top_p` / `presence_penalty` / `frequency_penalty`：DeepSeek 思考模式下这些参数不生效（设置不报错但被忽略），暴露出来会造成“调了参数但没效果”的误解；如未来支持非思考模型或其它 provider 再按需加入。
- `thinking` / 思考开关：gish 使用 OpenAI Chat Completions 格式，该字段属于其它 API 形状；v1 明确不传。
- `tools` / `tool_choice` / 并行工具调用 `n`：工具 schema 硬编码是安全边界（模型不能通过改上下文扩大能力），v1 也明确不支持并行工具调用。
- `stream`：v1 不做流式，配置无意义。
- `stop`、`user`、`response_format` 等：当前 agent 场景收益低，且增加行为差异与复杂度；需要时优先通过 system prompt 约束。
- 运行期常量（`MAX_TURNS`、`DEFAULT_TIMEOUT_S`、`MAX_TIMEOUT_S`、`OUTPUT_MAX_CHARS`）：目前仍是代码常量以保证行为可预测；若未来开放，建议放在 `gish.toml` 的独立运行期字段并保留安全上限。

## 不进入配置文件的项

`MAX_TURNS`、`DEFAULT_TIMEOUT_S`、`MAX_TIMEOUT_S`、`OUTPUT_MAX_CHARS`、工具 schema 均为代码常量。`DEEPSEEK_API_KEY` 环境变量被忽略。
