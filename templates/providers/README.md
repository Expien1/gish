# Provider templates

Drop-in `[provider]` fragments for common OpenAI-compatible Chat Completions
endpoints. Each file lists only the required fields plus a few common /
officially recommended optional fields; **check the official docs linked at the
top of each file** for the full parameter list (parameters vary by model and
change over time). `Verified` is the date the template was last checked.

Usage:

```sh
# copy the [provider] block into your project gish.toml and fill in api_key, or
gish -f templates/providers/glm.toml "your task"
```

`api_key` is intentionally empty (never commit keys). Any `[provider]` key not
recognized by gish is passed through to the request body as-is; see
[../../docs/en/config.md](../../docs/en/config.md).

| File | Provider | Default `base_url` | Model example | Thinking switch | Notes |
|---|---|---|---|---|---|
| `deepseek.toml` | DeepSeek | `https://api.deepseek.com` | `deepseek-flash` | `reasoning_effort` | Reference implementation |
| `qwen-bailian.toml` | Ali Bailian / Qwen | `https://dashscope.aliyuncs.com/compatible-mode/v1` | `qwen-plus` | `enable_thinking` / `reasoning_effort` | Also hosts other CN models |
| `kimi.toml` | Moonshot Kimi | `https://api.moonshot.cn/v1` | `kimi-k3` | per model family (`reasoning_effort` / `thinking.type` / `enable_thinking`) | Model IDs change often |
| `glm.toml` | Zhipu GLM | `https://open.bigmodel.cn/api/paas/v4` | `glm-5.3` | `thinking.type` + `reasoning_effort` | GLM-5.3/5.4 force thinking |
| `doubao-ark.toml` | Volcano Ark / Doubao | `https://ark.cn-beijing.volces.com/api/v3` | `doubao-seed-2-2-turbo-261215` | `thinking.type` / `reasoning_effort` | `model` may be an endpoint ID (`ep-...`); encrypted reasoning fields are preserved by gish |
| `minimax.toml` | MiniMax | `https://api.minimax.cn/v1` | `MiniMax-M3` | check docs | International host differs |
| `siliconflow.toml` | SiliconFlow | `https://api.siliconflow.cn/v1` | `deepseek-ai/DeepSeek-V3` | model-dependent | Aggregator |
| `qianfan.toml` | Baidu Qianfan | `https://qianfan.baidubce.com/v2` | `deepseek-v3.1-250821` | check docs | Key format `bce-v3/...` |
| `hunyuan-tokenhub.toml` | Tencent Hunyuan / TokenHub | `https://tokenhub.tencentmaas.com` | `hy4-flash` | `thinking.type` / `reasoning_effort` | Region hosts available |
| `spark.toml` | iFlytek Spark | `https://spark-api-open.xf-yun.com/v2` | `spark-x` | `thinking.type` | Endpoint version must match the model (X2 uses `/x2`) |
| `stepfun.toml` | StepFun | `https://api.stepfun.com/v1` | `step-5` | `reasoning_effort` | `step-3.7-flash`: low/medium/high |
| `openai.toml` | OpenAI | `https://api.openai.com/v1` | `gpt-4o-mini` | `reasoning_effort` | Chat Completions still supported |
