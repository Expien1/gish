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
api_key = "sk-..."            # 必填（实际运行 agent 时），否则退出 2：gish: api_key not set in config
base_url = "https://api.deepseek.com"
model = "deepseek-flash"
reasoning_effort = "high"     # 可选：minimal|low|medium|high|xhigh|max|ultra
```

- `api_key`：仅从配置文件读取，**不使用环境变量**；不会写入 stdout、JSONL 或日志。空值视为非法配置。
- `reasoning_effort` 可选；不填则请求中不携带该字段，使用厂商默认。
- 想使用不同模型/端点：分别准备两个配置文件，以 `--config` 选择，例如 `gish -f pro.toml "任务"`。
- 解析器支持 `key = "字符串"`、`#` 注释、空行与基本转义；未知 key 报错。
- 配置文件包含密钥：建议将 `gish.toml` 加入 `.gitignore`，不要把真实 key 提交到版本库。

## 不进入配置文件的项

`MAX_TURNS`、`DEFAULT_TIMEOUT_S`、`MAX_TIMEOUT_S`、`OUTPUT_MAX_CHARS`、工具 schema 均为代码常量。`DEEPSEEK_API_KEY` 环境变量被忽略。
