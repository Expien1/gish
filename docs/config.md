# 配置

需求依据见 [SPEC.md](../SPEC.md) §6。

## 优先级（高到低）

1. 命令行 `--model`
2. 项目级 `.gish.toml`：从 cwd 向上查找，遇到包含 `.git` 的目录（检查该目录后停止）或文件系统根为止
3. 用户级 `$XDG_CONFIG_HOME/gish/config.toml`，否则 `~/.config/gish/config.toml`（Windows 回退 `%USERPROFILE%\.config\gish\config.toml`）
4. 内置默认值：`base_url = "https://api.deepseek.com"`，`model = "deepseek-flash"`

逐级覆盖：高优先级出现的字段覆盖低优先级，未出现的字段继承低优先级；缺失的配置文件静默忽略，语法错误或非法值以退出码 2 报错。

## 字段（仅允许以下三项）

```toml
base_url = "https://api.deepseek.com"
model = "deepseek-flash"
reasoning_effort = "high"
```

- `reasoning_effort` 可选：取值 `minimal` / `low` / `medium` / `high` / `xhigh` / `max` / `ultra`；不填则请求中不携带该字段，使用厂商默认。
- 解析器支持 `key = "字符串"`、`#` 注释、空行与基本转义；未知 key 报错。

## 不进入配置文件的项

- `DEEPSEEK_API_KEY`：只从环境变量读取，无 `--api-key`；缺失时在写文件/发请求前以退出码 2 退出。
- 代码常量：`MAX_TURNS`、`DEFAULT_TIMEOUT_S`、`MAX_TIMEOUT_S`、`OUTPUT_MAX_CHARS`、工具 schema。
