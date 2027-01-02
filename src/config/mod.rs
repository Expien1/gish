//! Configuration loading.
//!
//! Config files group keys into three TOML tables:
//! `[provider]` (`api_key`, `base_url`, `model`, `headers`, plus arbitrary passthrough keys),
//! `[runtime]` (`shell`, `max_turns`, `max_tool_result_chars`, `obfuscate_api_key`, `enable_tools`, `save_context`),
//! `[output]` (`format`, `metadata`, `tools`, `thinking`, `color`), and
//! `[repair]` (`invalid_lines`, `tool_pairing`).
//!
//! Without `--config`: built-in defaults, overlaid by the user config
//! (`$XDG_CONFIG_HOME/gish/config.toml` or `~/.config/gish/config.toml`), then
//! the nearest project `gish.toml` found by walking up from cwd to the git root
//! or filesystem root. With `--config <path>`, only defaults + that file are used.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde_json::{Map, Value};

mod parse;
mod paths;
mod template;
mod write;

#[cfg(test)]
mod tests;

pub use parse::parse;
pub use paths::{default_user_config_path, find_project_config};
#[cfg(test)]
pub use template::init_template;
pub use template::write_init_template;
pub use write::{write_api_key, write_shell_setting};

/// Default project config file name.
pub const DEFAULT_CONFIG_FILE: &str = "gish.toml";

/// Default maximum characters kept from one tool result.
pub const DEFAULT_MAX_TOOL_RESULT_CHARS: usize = 20_000;

/// When to emit ANSI color sequences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorChoice {
    /// Color only on terminals that support/expect color (default).
    #[default]
    Auto,
    /// Always emit ANSI color sequences (never colors JSON stdout).
    Always,
    /// Never emit ANSI color sequences.
    Never,
}

impl FromStr for ColorChoice {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "auto" => Ok(ColorChoice::Auto),
            "always" => Ok(ColorChoice::Always),
            "never" => Ok(ColorChoice::Never),
            other => Err(format!(
                "invalid color mode `{other}` (expected `auto`, `always`, or `never`)"
            )),
        }
    }
}

/// Output format for stdout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputFormat {
    /// Human-readable plain text (default).
    #[default]
    Text,
    /// Single JSON object following OpenAI-native message shape.
    Json,
    /// One compact JSON object per line (JSON Lines), same message set as `Json`.
    Jsonl,
}

impl FromStr for OutputFormat {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "text" => Ok(OutputFormat::Text),
            "json" => Ok(OutputFormat::Json),
            "jsonl" => Ok(OutputFormat::Jsonl),
            other => Err(format!(
                "invalid output format `{other}` (expected `text`, `json`, or `jsonl`)"
            )),
        }
    }
}

/// How much tool information to include in incremental output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolOutputMode {
    /// Do not output tool calls or tool results (default).
    #[default]
    Off,
    /// Output only the tool call commands.
    CallOnly,
    /// Output tool call commands followed by model-visible tool results.
    All,
}

impl FromStr for ToolOutputMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "off" => Ok(ToolOutputMode::Off),
            "call_only" => Ok(ToolOutputMode::CallOnly),
            "all" => Ok(ToolOutputMode::All),
            other => Err(format!(
                "invalid tools mode `{other}` (expected `off`, `call_only`, or `all`)"
            )),
        }
    }
}

/// Provider settings (`[provider]`).
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderConfig {
    /// API key; `None` when not configured.
    pub api_key: Option<String>,
    /// Base URL of the OpenAI-compatible API, without `/chat/completions`.
    /// Required at run time unless `endpoint` is set; empty means not configured.
    pub base_url: String,
    /// Optional full endpoint URL; overrides `{base_url}/chat/completions` when set.
    pub endpoint: Option<String>,
    /// Model name sent in each request. Required at run time; empty means not configured.
    pub model: String,
    /// Extra HTTP headers (gish-managed names already filtered out).
    pub headers: BTreeMap<String, String>,
    /// Provider passthrough fields merged into the request body top level
    /// (including `reasoning_effort`, `max_tokens`, `thinking`, `temperature`, ...).
    pub body_extras: Map<String, Value>,
}

/// Runtime settings (`[runtime]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfig {
    /// Explicit shell path or executable name; `None` means auto-detect.
    pub shell: Option<PathBuf>,
    /// Maximum provider turns per run; `None` means unlimited. Default 1024.
    pub max_turns: Option<u32>,
    /// Maximum characters kept from one tool result; `0` means no truncation.
    /// Default 20_000.
    pub max_tool_result_chars: usize,
    /// Obfuscate a plaintext `api_key` and write it back to its config file.
    pub obfuscate_api_key: bool,
    /// Advertise and execute the `shell` tool; `false` is pure text chat.
    pub enable_tools: bool,
    /// Write this run's messages (and repairs) back to the context file.
    pub save_context: bool,
}

/// Output settings (`[output]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputConfig {
    /// Output format (text, JSON, or JSON Lines).
    pub format: OutputFormat,
    /// Include aggregate `usage` in JSON output.
    pub metadata: bool,
    /// Tool output granularity.
    pub tools: ToolOutputMode,
    /// Include model reasoning in output.
    pub thinking: bool,
    /// When to emit ANSI colors for text output.
    pub color: ColorChoice,
    /// Stream plain-text output incrementally (never with JSON/JSONL output).
    pub stream: bool,
}

/// Context auto-repair switches (`[repair]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairConfig {
    /// Delete invalid JSON lines after line 1 and write the file back.
    pub invalid_lines: bool,
    /// Drop unpaired `tool` / `tool_calls` messages and write the file back.
    pub tool_pairing: bool,
}

/// Effective runtime configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Provider-related settings.
    pub provider: ProviderConfig,
    /// Runtime environment settings.
    pub runtime: RuntimeConfig,
    /// Output policy.
    pub output: OutputConfig,
    /// Context auto-repair switches.
    pub repair: RepairConfig,
}

/// Effective config plus the file that provided the highest-priority layer
/// (used to persist an auto-detected shell path back into the config file).
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedConfig {
    /// Effective configuration.
    pub config: Config,
    /// Highest-priority existing config file, if any.
    pub source_file: Option<PathBuf>,
    /// Config file that provided the effective `api_key`, if any.
    pub api_key_source: Option<PathBuf>,
    /// Non-fatal provider configuration warnings (printed once per run).
    pub warnings: Vec<String>,
}

impl Config {
    fn defaults() -> Config {
        Config {
            provider: ProviderConfig {
                api_key: None,
                base_url: String::new(),
                endpoint: None,
                model: String::new(),
                headers: BTreeMap::new(),
                body_extras: Map::new(),
            },
            runtime: RuntimeConfig {
                shell: None,
                max_turns: Some(1024),
                max_tool_result_chars: DEFAULT_MAX_TOOL_RESULT_CHARS,
                obfuscate_api_key: true,
                enable_tools: true,
                save_context: true,
            },
            output: OutputConfig {
                format: OutputFormat::Text,
                metadata: false,
                tools: ToolOutputMode::Off,
                thinking: false,
                color: ColorChoice::Auto,
                stream: false,
            },
            repair: RepairConfig {
                invalid_lines: true,
                tool_pairing: true,
            },
        }
    }
}

/// A single config file's fields; `None` means "inherit from lower priority".
#[derive(Debug, Default, Clone, PartialEq)]
pub struct FileConfig {
    /// Fields from `[provider]`.
    pub provider: ProviderFile,
    /// Fields from `[runtime]`.
    pub runtime: RuntimeFile,
    /// Fields from `[output]`.
    pub output: OutputFile,
    /// Fields from `[repair]`.
    pub repair: RepairFile,
}

/// One config file's `[provider]` fields.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ProviderFile {
    /// `api_key` from the file, if present and non-empty.
    pub api_key: Option<String>,
    /// `base_url` from the file, if present.
    pub base_url: Option<String>,
    /// `endpoint` from the file, if present (full URL override).
    pub endpoint: Option<String>,
    /// `model` from the file, if present.
    pub model: Option<String>,
    /// `headers` from the file.
    pub headers: BTreeMap<String, String>,
    /// Provider passthrough fields from the file.
    pub body_extras: Map<String, Value>,
    /// Keys written by the user that gish owns or reserves (ignored + warned).
    pub ignored_keys: Vec<String>,
}

/// One config file's `[runtime]` fields.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RuntimeFile {
    /// `shell` from the file, if present and non-empty.
    pub shell: Option<String>,
    /// `max_turns` from the file: `None` = not specified, `Some(None)` = unlimited (0), `Some(Some(n))` = limit n.
    pub max_turns: Option<Option<u32>>,
    /// `max_tool_result_chars` from the file, if present.
    pub max_tool_result_chars: Option<usize>,
    /// `obfuscate_api_key` from the file, if present.
    pub obfuscate_api_key: Option<bool>,
    /// `enable_tools` from the file, if present.
    pub enable_tools: Option<bool>,
    /// `save_context` from the file, if present.
    pub save_context: Option<bool>,
}

/// One config file's `[output]` fields.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OutputFile {
    /// `format` from the file, if present.
    pub format: Option<OutputFormat>,
    /// `metadata` from the file, if present.
    pub metadata: Option<bool>,
    /// `tools` from the file, if present.
    pub tools: Option<ToolOutputMode>,
    /// `thinking` from the file, if present.
    pub thinking: Option<bool>,
    /// `color` from the file, if present.
    pub color: Option<ColorChoice>,
    /// `stream` from the file, if present.
    pub stream: Option<bool>,
}

/// One config file's `[repair]` fields.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RepairFile {
    /// `invalid_lines` from the file, if present.
    pub invalid_lines: Option<bool>,
    /// `tool_pairing` from the file, if present.
    pub tool_pairing: Option<bool>,
}

/// Resolve the effective config using the real process environment.
pub fn resolve(config_file: Option<&Path>) -> Result<LoadedConfig, String> {
    if let Some(path) = config_file {
        return resolve_explicit(path);
    }
    let cwd = std::env::current_dir().map_err(|e| format!("cannot read cwd: {e}"))?;
    let project = find_project_config(&cwd);
    let user = default_user_config_path();
    resolve_layered(project.as_deref(), user.as_deref())
}

/// Resolve from defaults plus one explicit config file.
pub fn resolve_explicit(path: &Path) -> Result<LoadedConfig, String> {
    let mut config = Config::defaults();
    let layer = load_file_required(path)?;
    let api_key_source = layer.provider.api_key.is_some().then(|| path.to_path_buf());
    let ignored = layer.provider.ignored_keys.clone();
    apply(&mut config, layer);
    let warnings = finalize_provider(&mut config, &ignored);
    Ok(LoadedConfig {
        config,
        source_file: Some(path.to_path_buf()),
        api_key_source,
        warnings,
    })
}

/// Resolve config from explicit layer paths (used by tests and `resolve`).
///
/// Missing files are silently skipped; malformed files are errors. The higher
/// priority existing file is reported as `source_file` (project over user).
pub fn resolve_layered(
    project_config: Option<&Path>,
    user_config: Option<&Path>,
) -> Result<LoadedConfig, String> {
    let mut config = Config::defaults();
    let mut source_file = None;
    let mut api_key_source = None;
    let mut ignored = Vec::new();
    for path in [user_config, project_config].into_iter().flatten() {
        if let Some(layer) = load_file(path)? {
            if layer.provider.api_key.is_some() {
                api_key_source = Some(path.to_path_buf());
            }
            ignored.extend(layer.provider.ignored_keys.iter().cloned());
            apply(&mut config, layer);
            source_file = Some(path.to_path_buf());
        }
    }
    let warnings = finalize_provider(&mut config, &ignored);
    Ok(LoadedConfig {
        config,
        source_file,
        api_key_source,
        warnings,
    })
}

fn apply(config: &mut Config, layer: FileConfig) {
    let p = layer.provider;
    if let Some(v) = p.api_key {
        config.provider.api_key = Some(v);
    }
    if let Some(v) = p.base_url {
        config.provider.base_url = v;
    }
    if let Some(v) = p.endpoint {
        config.provider.endpoint = Some(v);
    }
    if let Some(v) = p.model {
        config.provider.model = v;
    }
    // Headers and passthrough fields merge per key; higher layers replace whole values.
    config.provider.headers.extend(p.headers);
    for (key, value) in p.body_extras {
        config.provider.body_extras.insert(key, value);
    }
    let r = layer.runtime;
    if let Some(v) = r.shell {
        config.runtime.shell = Some(PathBuf::from(v));
    }
    if let Some(v) = r.max_turns {
        config.runtime.max_turns = v;
    }
    if let Some(v) = r.max_tool_result_chars {
        config.runtime.max_tool_result_chars = v;
    }
    if let Some(v) = r.obfuscate_api_key {
        config.runtime.obfuscate_api_key = v;
    }
    if let Some(v) = r.enable_tools {
        config.runtime.enable_tools = v;
    }
    if let Some(v) = r.save_context {
        config.runtime.save_context = v;
    }
    let o = layer.output;
    if let Some(v) = o.format {
        config.output.format = v;
    }
    if let Some(v) = o.metadata {
        config.output.metadata = v;
    }
    if let Some(v) = o.tools {
        config.output.tools = v;
    }
    if let Some(v) = o.thinking {
        config.output.thinking = v;
    }
    if let Some(v) = o.color {
        config.output.color = v;
    }
    if let Some(v) = o.stream {
        config.output.stream = v;
    }
    let rp = layer.repair;
    if let Some(v) = rp.invalid_lines {
        config.repair.invalid_lines = v;
    }
    if let Some(v) = rp.tool_pairing {
        config.repair.tool_pairing = v;
    }
}

/// Apply the gish-managed header policy and collect provider warnings.
///
/// Pure with respect to the effective config: mutates only to remove
/// gish-managed headers. Warning order is stable and deduplicated.
fn finalize_provider(config: &mut Config, ignored: &[String]) -> Vec<String> {
    let (headers, mut warnings) = filter_managed_headers(&config.provider.headers);
    config.provider.headers = headers;
    warnings.extend(provider_warnings(&config.provider.body_extras, ignored));
    warnings
}

/// Split headers into (kept, warnings), dropping gish-managed names.
fn filter_managed_headers(
    headers: &BTreeMap<String, String>,
) -> (BTreeMap<String, String>, Vec<String>) {
    let mut kept = BTreeMap::new();
    let mut warnings = Vec::new();
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("authorization") || name.eq_ignore_ascii_case("content-type") {
            let warning =
                format!("provider: header `{name}` is managed by gish and will be ignored");
            push_unique(&mut warnings, warning);
        } else {
            kept.insert(name.clone(), value.clone());
        }
    }
    (kept, warnings)
}

/// Build warnings for ignored/unsupported provider keys and risky passthrough fields.
fn provider_warnings(body_extras: &Map<String, Value>, ignored: &[String]) -> Vec<String> {
    let mut warnings = Vec::new();
    for key in ignored {
        if !parse::GISH_OWNED_BODY_KEYS.contains(&key.as_str()) {
            continue;
        }
        push_unique(
            &mut warnings,
            format!("provider: field `{key}` is managed by gish and will be ignored"),
        );
    }
    if body_extras.contains_key("stream_options") {
        push_unique(
            &mut warnings,
            "provider: field `stream_options` is passed through, but gish sends non-streaming requests; the provider may reject it".to_string(),
        );
    }
    warnings
}

fn push_unique(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// Load one config file. Returns `Ok(None)` when the file does not exist.
pub fn load_file(path: &Path) -> Result<Option<FileConfig>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    parse(&text)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Load one config file, failing if it does not exist.
pub fn load_file_required(path: &Path) -> Result<FileConfig, String> {
    load_file(path)?.ok_or_else(|| format!("config file not found: {}", path.display()))
}
