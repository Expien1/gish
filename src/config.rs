//! Configuration loading.
//!
//! Config files group keys into three TOML tables:
//! `[provider]` (`api_key`, `base_url`, `model`, `reasoning_effort`, `max_tokens`),
//! `[runtime]` (`shell`, `max_turns`, `obfuscate_api_key`, `enable_tools`),
//! `[output]` (`format`, `metadata`, `tools`, `thinking`, `color`), and
//! `[repair]` (`invalid_lines`, `tool_pairing`).
//!
//! Without `--config`: built-in defaults, overlaid by the user config
//! (`$XDG_CONFIG_HOME/gish/config.toml` or `~/.config/gish/config.toml`), then
//! the nearest project `gish.toml` found by walking up from cwd to the git root
//! or filesystem root. With `--config <path>`, only defaults + that file are used.

use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::style::ColorChoice;

/// Default project config file name.
pub const DEFAULT_CONFIG_FILE: &str = "gish.toml";

/// Built-in default base URL.
pub const DEFAULT_BASE_URL: &str = "https://api.deepseek.com";
/// Built-in default model name.
pub const DEFAULT_MODEL: &str = "deepseek-flash";

/// Values accepted for `reasoning_effort` (all map to a real effort level on DeepSeek).
const REASONING_EFFORTS: &[&str] = &["minimal", "low", "medium", "high", "xhigh", "max", "ultra"];

/// Output format for stdout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputFormat {
    /// Human-readable plain text (default).
    #[default]
    Text,
    /// Single JSON object following OpenAI-native message shape.
    Json,
}

impl FromStr for OutputFormat {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "text" => Ok(OutputFormat::Text),
            "json" => Ok(OutputFormat::Json),
            other => Err(format!(
                "invalid output format `{other}` (expected `text` or `json`)"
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderConfig {
    /// API key; `None` when not configured.
    pub api_key: Option<String>,
    /// Base URL of the OpenAI-compatible API, without `/chat/completions`.
    pub base_url: String,
    /// Model name sent in each request.
    pub model: String,
    /// Optional `reasoning_effort` passed through to the provider.
    pub reasoning_effort: Option<String>,
    /// Optional completion token cap sent as `max_tokens`.
    pub max_tokens: Option<u32>,
}

/// Runtime settings (`[runtime]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfig {
    /// Explicit shell path or executable name; `None` means auto-detect.
    pub shell: Option<PathBuf>,
    /// Maximum provider turns per run; `None` means unlimited.
    pub max_turns: Option<u32>,
    /// Obfuscate a plaintext `api_key` and write it back to its config file.
    pub obfuscate_api_key: bool,
    /// Advertise and execute the `shell` tool; `false` is pure text chat.
    pub enable_tools: bool,
}

/// Output settings (`[output]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputConfig {
    /// Output format (text or JSON).
    pub format: OutputFormat,
    /// Include aggregate `usage` in JSON output.
    pub metadata: bool,
    /// Tool output granularity.
    pub tools: ToolOutputMode,
    /// Include model reasoning in output.
    pub thinking: bool,
    /// When to emit ANSI colors for text output.
    pub color: ColorChoice,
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
#[derive(Debug, Clone, PartialEq, Eq)]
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedConfig {
    /// Effective configuration.
    pub config: Config,
    /// Highest-priority existing config file, if any.
    pub source_file: Option<PathBuf>,
    /// Config file that provided the effective `api_key`, if any.
    pub api_key_source: Option<PathBuf>,
}

impl Config {
    fn defaults() -> Config {
        Config {
            provider: ProviderConfig {
                api_key: None,
                base_url: DEFAULT_BASE_URL.into(),
                model: DEFAULT_MODEL.into(),
                reasoning_effort: None,
                max_tokens: None,
            },
            runtime: RuntimeConfig {
                shell: None,
                max_turns: None,
                obfuscate_api_key: true,
                enable_tools: true,
            },
            output: OutputConfig {
                format: OutputFormat::Text,
                metadata: false,
                tools: ToolOutputMode::Off,
                thinking: false,
                color: ColorChoice::Auto,
            },
            repair: RepairConfig {
                invalid_lines: true,
                tool_pairing: true,
            },
        }
    }
}

/// A single config file's fields; `None` means "inherit from lower priority".
#[derive(Debug, Default, Clone, PartialEq, Eq)]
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
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ProviderFile {
    /// `api_key` from the file, if present and non-empty.
    pub api_key: Option<String>,
    /// `base_url` from the file, if present.
    pub base_url: Option<String>,
    /// `model` from the file, if present.
    pub model: Option<String>,
    /// `reasoning_effort` from the file, if present.
    pub reasoning_effort: Option<String>,
    /// `max_tokens` from the file, if present.
    pub max_tokens: Option<u32>,
}

/// One config file's `[runtime]` fields.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RuntimeFile {
    /// `shell` from the file, if present and non-empty.
    pub shell: Option<String>,
    /// `max_turns` from the file: `None` = not specified, `Some(None)` = unlimited (0), `Some(Some(n))` = limit n.
    pub max_turns: Option<Option<u32>>,
    /// `obfuscate_api_key` from the file, if present.
    pub obfuscate_api_key: Option<bool>,
    /// `enable_tools` from the file, if present.
    pub enable_tools: Option<bool>,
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
    apply(&mut config, layer);
    Ok(LoadedConfig {
        config,
        source_file: Some(path.to_path_buf()),
        api_key_source,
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
    for path in [user_config, project_config].into_iter().flatten() {
        if let Some(layer) = load_file(path)? {
            if layer.provider.api_key.is_some() {
                api_key_source = Some(path.to_path_buf());
            }
            apply(&mut config, layer);
            source_file = Some(path.to_path_buf());
        }
    }
    Ok(LoadedConfig {
        config,
        source_file,
        api_key_source,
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
    if let Some(v) = p.model {
        config.provider.model = v;
    }
    if let Some(v) = p.reasoning_effort {
        config.provider.reasoning_effort = Some(v);
    }
    if let Some(v) = p.max_tokens {
        config.provider.max_tokens = Some(v);
    }
    let r = layer.runtime;
    if let Some(v) = r.shell {
        config.runtime.shell = Some(PathBuf::from(v));
    }
    if let Some(v) = r.max_turns {
        config.runtime.max_turns = v;
    }
    if let Some(v) = r.obfuscate_api_key {
        config.runtime.obfuscate_api_key = v;
    }
    if let Some(v) = r.enable_tools {
        config.runtime.enable_tools = v;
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
    let rp = layer.repair;
    if let Some(v) = rp.invalid_lines {
        config.repair.invalid_lines = v;
    }
    if let Some(v) = rp.tool_pairing {
        config.repair.tool_pairing = v;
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Provider,
    Runtime,
    Output,
    Repair,
}

/// Parse the minimal TOML subset gish supports: `[provider]`/`[runtime]`/`[output]`/`[repair]`
/// tables with `key = "string"` / `true|false` / non-negative integer values and `#` comments.
pub fn parse(text: &str) -> Result<FileConfig, String> {
    let mut cfg = FileConfig::default();
    let mut section: Option<Section> = None;
    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            let name = line
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .map(str::trim)
                .ok_or_else(|| format!("line {line_no}: malformed section header"))?;
            section = Some(match name {
                "provider" => Section::Provider,
                "runtime" => Section::Runtime,
                "output" => Section::Output,
                "repair" => Section::Repair,
                other => {
                    return Err(format!(
                        "line {line_no}: unknown section `[{other}]` (expected [provider], [runtime], [output], or [repair])"
                    ));
                }
            });
            continue;
        }
        let (key, raw_value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {line_no}: expected `key = value`"))?;
        let key = key.trim();
        let raw_value = raw_value.trim();
        let Some(section) = section else {
            return Err(format!(
                "line {line_no}: key `{key}` must be inside [provider], [runtime], [output], or [repair]"
            ));
        };
        match section {
            Section::Provider => match key {
                "api_key" | "base_url" | "model" | "reasoning_effort" => {
                    let value = parse_string(raw_value)
                        .ok_or_else(|| format!("line {line_no}: value must be a quoted string"))?;
                    match key {
                        "base_url" => {
                            if value.is_empty() {
                                return Err(format!("line {line_no}: base_url must not be empty"));
                            }
                            cfg.provider.base_url = Some(value);
                        }
                        "model" => {
                            if value.is_empty() {
                                return Err(format!("line {line_no}: model must not be empty"));
                            }
                            cfg.provider.model = Some(value);
                        }
                        "reasoning_effort" => {
                            if !REASONING_EFFORTS.contains(&value.as_str()) {
                                return Err(format!(
                                    "line {line_no}: invalid reasoning_effort `{value}` (expected one of: {})",
                                    REASONING_EFFORTS.join(", ")
                                ));
                            }
                            cfg.provider.reasoning_effort = Some(value);
                        }
                        "api_key" => {
                            cfg.provider.api_key = if value.trim().is_empty() {
                                None
                            } else {
                                Some(value)
                            };
                        }
                        _ => unreachable!(),
                    }
                }
                "max_tokens" => {
                    let value: u32 = raw_value.parse().map_err(|_| {
                        format!("line {line_no}: max_tokens must be a positive integer")
                    })?;
                    if value == 0 {
                        return Err(format!("line {line_no}: max_tokens must be >= 1"));
                    }
                    cfg.provider.max_tokens = Some(value);
                }
                other => {
                    return Err(format!(
                        "line {line_no}: unknown key `{other}` in [provider]"
                    ));
                }
            },
            Section::Runtime => match key {
                "shell" => {
                    let value = parse_string(raw_value)
                        .ok_or_else(|| format!("line {line_no}: value must be a quoted string"))?;
                    cfg.runtime.shell = if value.trim().is_empty() {
                        None
                    } else {
                        Some(value)
                    };
                }
                "max_turns" => {
                    let value: u32 = raw_value.parse().map_err(|_| {
                        format!(
                            "line {line_no}: max_turns must be 0 (unlimited) or a positive integer"
                        )
                    })?;
                    cfg.runtime.max_turns = Some(if value == 0 { None } else { Some(value) });
                }
                "obfuscate_api_key" => {
                    cfg.runtime.obfuscate_api_key = Some(parse_bool(raw_value, key, line_no)?);
                }
                "enable_tools" => {
                    cfg.runtime.enable_tools = Some(parse_bool(raw_value, key, line_no)?);
                }
                other => {
                    return Err(format!(
                        "line {line_no}: unknown key `{other}` in [runtime]"
                    ));
                }
            },
            Section::Output => match key {
                "metadata" | "thinking" => {
                    let flag = parse_bool(raw_value, key, line_no)?;
                    if key == "metadata" {
                        cfg.output.metadata = Some(flag);
                    } else {
                        cfg.output.thinking = Some(flag);
                    }
                }
                "format" => {
                    let value = parse_string(raw_value)
                        .ok_or_else(|| format!("line {line_no}: value must be a quoted string"))?;
                    cfg.output.format = Some(
                        OutputFormat::from_str(&value)
                            .map_err(|e| format!("line {line_no}: {e}"))?,
                    );
                }
                "tools" => {
                    let value = parse_string(raw_value)
                        .ok_or_else(|| format!("line {line_no}: value must be a quoted string"))?;
                    cfg.output.tools = Some(
                        ToolOutputMode::from_str(&value)
                            .map_err(|e| format!("line {line_no}: {e}"))?,
                    );
                }
                "color" => {
                    let value = parse_string(raw_value)
                        .ok_or_else(|| format!("line {line_no}: value must be a quoted string"))?;
                    cfg.output.color = Some(
                        ColorChoice::from_str(&value)
                            .map_err(|e| format!("line {line_no}: {e}"))?,
                    );
                }
                other => return Err(format!("line {line_no}: unknown key `{other}` in [output]")),
            },
            Section::Repair => match key {
                "invalid_lines" => {
                    cfg.repair.invalid_lines = Some(parse_bool(raw_value, key, line_no)?);
                }
                "tool_pairing" => {
                    cfg.repair.tool_pairing = Some(parse_bool(raw_value, key, line_no)?);
                }
                other => {
                    return Err(format!("line {line_no}: unknown key `{other}` in [repair]"));
                }
            },
        }
    }
    Ok(cfg)
}

fn parse_bool(raw: &str, key: &str, line_no: usize) -> Result<bool, String> {
    match raw {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(format!(
            "line {line_no}: {key} must be `true` or `false`, got `{other}`"
        )),
    }
}

fn strip_comment(line: &str) -> &str {
    // Scan carefully so a `#` inside a quoted string is preserved.
    let mut in_string = false;
    for (i, ch) in line.char_indices() {
        match ch {
            '"' => in_string = !in_string,
            '#' if !in_string => return &line[..i],
            _ => {}
        }
    }
    line
}

fn parse_string(value: &str) -> Option<String> {
    let inner = value.strip_prefix('"')?.strip_suffix('"')?;
    // Reject unescaped quotes; support basic escapes `\"`, `\\`, `\n`, `\t`.
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                _ => return None,
            },
            '"' => return None,
            _ => out.push(ch),
        }
    }
    Some(out)
}

/// Escape a string for use inside a double-quoted TOML value gish can parse.
pub fn escape_toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}

/// Config template written by `gish --init`.
///
/// `[runtime]`/`[output]` defaults are written explicitly; `[provider]` options
/// stay commented out because they are provider-side settings.
pub fn init_template(shell_path: Option<&str>) -> String {
    let shell_line = match shell_path {
        Some(path) => format!("\"{}\"", escape_toml_string(path)),
        None => "\"\"".to_string(),
    };
    format!(
        r#"# gish configuration (created by `gish --init`)

# Provider options: provider-side settings, not gish runtime defaults.
# gish has built-in fallbacks for base_url/model when omitted; uncomment to override.
[provider]
# api_key = "sk-..."                  # required to run the agent; fill it in manually
# base_url = "{DEFAULT_BASE_URL}"
# model = "{DEFAULT_MODEL}"
# reasoning_effort = "high"           # minimal|low|medium|high|xhigh|max|ultra
# max_tokens = 4096                   # optional completion token cap

# gish runtime defaults (explicitly filled in).
[runtime]
shell = {shell_line}  # shell executable; auto-detected and pinned to an absolute path
max_turns = 0                         # max provider turns per run; 0 = unlimited
obfuscate_api_key = true              # obfuscate a plaintext api_key and write it back
enable_tools = true                   # false = pure text chat (no shell tool sent)

# Output policy defaults (explicitly filled in).
[output]
format = "text"                       # text | json
metadata = false                      # JSON only: include aggregate usage
tools = "off"                         # off | call_only | all
thinking = false                      # include model reasoning_content
color = "auto"                        # auto | always | never

# Context auto-repair (explicitly filled in).
[repair]
invalid_lines = true                  # delete malformed JSON lines after line 1
tool_pairing = true                   # drop unpaired tool / tool_calls messages
"#
    )
}

/// Write the initial config template to `path`. Returns `Ok(false)` (leaving the
/// file untouched) when it already exists.
pub fn write_init_template(path: &Path, shell_path: Option<&str>) -> Result<bool, String> {
    use std::io::Write;
    let mut file = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(format!("cannot create {}: {e}", path.display())),
    };
    file.write_all(init_template(shell_path).as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(true)
}

/// Persist `api_key = "<stored>"` under `[provider]` in an existing config file,
/// preserving all other lines, comments and formatting.
pub fn write_api_key(path: &Path, stored: &str) -> Result<(), String> {
    write_string_setting(path, "provider", "api_key", stored)
}

/// Persist `shell = "<path>"` under `[runtime]` in an existing config file,
/// preserving all other lines, comments and formatting.
pub fn write_shell_setting(path: &Path, shell_path: &str) -> Result<(), String> {
    write_string_setting(path, "runtime", "shell", shell_path)
}

/// Replace `key = "<value>"` within `[<section>]`, keeping any trailing inline
/// comment; inserts the line after the section header when absent.
fn write_string_setting(
    path: &Path,
    section_name: &str,
    key_name: &str,
    value: &str,
) -> Result<(), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let new_line = format!("{key_name} = \"{}\"", escape_toml_string(value));
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut section: Option<String> = None;
    let mut section_header: Option<usize> = None;
    let mut replaced = false;
    for (i, line) in lines.iter_mut().enumerate() {
        let code = strip_comment(line).trim();
        if code.starts_with('[') && code.ends_with(']') {
            section = Some(code[1..code.len() - 1].trim().to_string());
            if section.as_deref() == Some(section_name) {
                section_header = Some(i);
            }
            continue;
        }
        if section.as_deref() == Some(section_name)
            && let Some((key, _)) = code.split_once('=')
            && key.trim() == key_name
        {
            let trimmed_start = line.len() - line.trim_start().len();
            let trailing = line[trimmed_start + code.len()..].trim();
            *line = if trailing.is_empty() {
                new_line.clone()
            } else {
                format!("{new_line}  {trailing}")
            };
            replaced = true;
            break;
        }
    }
    if !replaced {
        match section_header {
            Some(idx) => lines.insert(idx + 1, new_line),
            None => {
                lines.push(format!("[{section_name}]"));
                lines.push(new_line);
            }
        }
    }
    let content = format!("{}\n", lines.join("\n"));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("gish.toml");
    let tmp = path.with_file_name(format!(".{file_name}.write-{}.tmp", std::process::id()));
    let written = std::fs::write(&tmp, &content).and_then(|_| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(path, &content)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Walk up from `cwd` looking for `gish.toml`, stopping at the git root (inclusive)
/// or the filesystem root.
pub fn find_project_config(cwd: &Path) -> Option<PathBuf> {
    let mut dir = Some(cwd);
    while let Some(current) = dir {
        let candidate = current.join(DEFAULT_CONFIG_FILE);
        if candidate.is_file() {
            return Some(candidate);
        }
        if current.join(".git").exists() {
            return None;
        }
        dir = current.parent();
    }
    None
}

/// User config path: `$XDG_CONFIG_HOME/gish/config.toml`, else `~/.config/gish/config.toml`.
pub fn default_user_config_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("gish").join("config.toml"));
    }
    let home = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))?;
    Some(
        PathBuf::from(home)
            .join(".config")
            .join("gish")
            .join("config.toml"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gish-config-test-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn defaults_when_no_files() {
        let loaded = resolve_layered(None, None).unwrap();
        let cfg = loaded.config;
        assert_eq!(cfg.provider.base_url, DEFAULT_BASE_URL);
        assert_eq!(cfg.provider.model, DEFAULT_MODEL);
        assert_eq!(cfg.provider.reasoning_effort, None);
        assert_eq!(cfg.provider.api_key, None);
        assert_eq!(cfg.provider.max_tokens, None);
        assert_eq!(cfg.runtime.max_turns, None);
        assert_eq!(cfg.runtime.shell, None);
        assert_eq!(cfg.output.format, OutputFormat::Text);
        assert!(!cfg.output.metadata);
        assert_eq!(cfg.output.tools, ToolOutputMode::Off);
        assert!(!cfg.output.thinking);
        assert_eq!(cfg.output.color, ColorChoice::Auto);
        assert_eq!(loaded.source_file, None);
    }

    #[test]
    fn layered_override_order() {
        let dir = temp_dir("layers");
        let user = dir.join("user.toml");
        let project = dir.join("project.toml");
        fs::write(
            &user,
            "[provider]\nbase_url = \"https://user.example\"\nmodel = \"user-model\"\nreasoning_effort = \"medium\"\napi_key = \"user-key\"\nmax_tokens = 512\n[runtime]\nmax_turns = 100\nshell = \"user-shell\"\n[output]\nformat = \"json\"\nmetadata = true\ntools = \"all\"\nthinking = true\ncolor = \"always\"\n",
        )
        .unwrap();
        fs::write(
            &project,
            "[provider]\nmodel = \"project-model\"\napi_key = \"project-key\"\n[runtime]\nmax_turns = 0\nshell = \"project-shell\"\n[output]\ntools = \"call_only\"\n",
        )
        .unwrap();

        let loaded = resolve_layered(Some(&project), Some(&user)).unwrap();
        let cfg = loaded.config;
        assert_eq!(cfg.provider.base_url, "https://user.example");
        assert_eq!(cfg.provider.model, "project-model");
        assert_eq!(cfg.provider.reasoning_effort.as_deref(), Some("medium"));
        assert_eq!(cfg.provider.api_key.as_deref(), Some("project-key"));
        assert_eq!(cfg.provider.max_tokens, Some(512));
        assert_eq!(cfg.runtime.max_turns, None);
        assert_eq!(cfg.runtime.shell, Some(PathBuf::from("project-shell")));
        assert_eq!(cfg.output.format, OutputFormat::Json);
        assert!(cfg.output.metadata);
        assert_eq!(cfg.output.tools, ToolOutputMode::CallOnly);
        assert!(cfg.output.thinking);
        assert_eq!(cfg.output.color, ColorChoice::Always);
        assert_eq!(loaded.source_file, Some(project));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn explicit_config_ignores_layered_lookup() {
        let dir = temp_dir("explicit");
        let explicit = dir.join("other.toml");
        fs::write(
            &explicit,
            "[provider]\nmodel = \"other-model\"\napi_key = \"k\"\n",
        )
        .unwrap();
        let loaded = resolve_explicit(&explicit).unwrap();
        assert_eq!(loaded.config.provider.model, "other-model");
        assert_eq!(loaded.config.provider.api_key.as_deref(), Some("k"));
        assert_eq!(loaded.config.provider.base_url, DEFAULT_BASE_URL);
        assert_eq!(loaded.source_file, Some(explicit));

        let missing = dir.join("missing.toml");
        let err = resolve_explicit(&missing).unwrap_err();
        assert!(err.contains("config file not found"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_file_is_silently_ignored() {
        let dir = temp_dir("missing");
        let missing = dir.join("nope.toml");
        let loaded = resolve_layered(Some(&missing), Some(&missing)).unwrap();
        assert_eq!(loaded.config.provider.base_url, DEFAULT_BASE_URL);
        assert_eq!(loaded.source_file, None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_values_and_keys_are_errors() {
        assert!(parse("[provider]\nmodel = \"ok\"\nunknown = \"x\"\n").is_err());
        assert!(parse("[runtime]\nunknown = 1\n").is_err());
        assert!(parse("[output]\nunknown = true\n").is_err());
        assert!(parse("[gish]\nshell = \"bash\"\n").is_err()); // legacy section removed
        assert!(parse("[other]\nmodel = \"ok\"\n").is_err());
        assert!(parse("model = \"ok\"\n").is_err());
        assert!(parse("[provider]\nreasoning_effort = \"extreme\"\n").is_err());
        assert!(parse("[provider]\nmodel = unquoted\n").is_err());
        assert!(parse("[provider]\nbase_url = \"\"\n").is_err());
        assert!(parse("[runtime]\nmax_turns = -1\n").is_err());
        assert!(parse("[runtime]\nmax_turns = \"10\"\n").is_err());
        assert!(parse("[output]\nformat = \"xml\"\n").is_err());
        assert!(parse("[output]\ntools = \"call\"\n").is_err());
        assert!(parse("[output]\nthinking = maybe\n").is_err());
        assert!(parse("[output]\ncolor = \"sometimes\"\n").is_err());
        assert!(parse("[provider]\nmax_tokens = 0\n").is_err());
        assert!(parse("[provider]\nmax_tokens = \"10\"\n").is_err());
        assert!(parse("just garbage\n").is_err());
        assert!(parse("[provider\nmodel = \"x\"\n").is_err());
    }

    #[test]
    fn api_key_parses_and_empty_means_unset() {
        let cfg = parse("[provider]\napi_key = \"sk-test\"\n").unwrap();
        assert_eq!(cfg.provider.api_key.as_deref(), Some("sk-test"));
        let cfg = parse("[provider]\napi_key = \"\"\n").unwrap();
        assert_eq!(cfg.provider.api_key, None);
    }

    #[test]
    fn max_turns_parses_positive_and_zero_unlimited() {
        let cfg = parse("[runtime]\nmax_turns = 100\n").unwrap();
        assert_eq!(cfg.runtime.max_turns, Some(Some(100)));
        let cfg = parse("[runtime]\nmax_turns = 0\n").unwrap();
        assert_eq!(cfg.runtime.max_turns, Some(None));
        let cfg = parse("[runtime]\n").unwrap();
        assert_eq!(cfg.runtime.max_turns, None);
    }

    #[test]
    fn output_section_parses() {
        let cfg = parse(
            "[output]\nformat = \"json\"\nmetadata = true\ntools = \"call_only\"\nthinking = true\n",
        )
        .unwrap();
        assert_eq!(cfg.output.format, Some(OutputFormat::Json));
        assert_eq!(cfg.output.metadata, Some(true));
        assert_eq!(cfg.output.tools, Some(ToolOutputMode::CallOnly));
        assert_eq!(cfg.output.thinking, Some(true));
        let cfg = parse(
            "[output]\nformat = \"text\"\nmetadata = false\ntools = \"off\"\nthinking = false\n",
        )
        .unwrap();
        assert_eq!(cfg.output.format, Some(OutputFormat::Text));
        assert_eq!(cfg.output.metadata, Some(false));
        assert_eq!(cfg.output.tools, Some(ToolOutputMode::Off));
        assert_eq!(cfg.output.thinking, Some(false));
        let cfg = parse("[output]\ntools = \"all\"\n").unwrap();
        assert_eq!(cfg.output.tools, Some(ToolOutputMode::All));
        let cfg = parse("[output]\ncolor = \"never\"\n").unwrap();
        assert_eq!(cfg.output.color, Some(ColorChoice::Never));
    }

    #[test]
    fn comments_and_blank_lines_allowed() {
        let cfg = parse("# comment\n\n[provider]\nmodel = \"m\" # trailing\n").unwrap();
        assert_eq!(cfg.provider.model.as_deref(), Some("m"));
    }

    #[test]
    fn init_template_is_validation_safe() {
        let text = init_template(Some(r"C:\Program Files\PowerShell\7\pwsh.exe"));
        let cfg = parse(&text).unwrap();
        // [runtime]/[output] defaults are active and explicit.
        assert_eq!(cfg.runtime.max_turns, Some(None));
        assert_eq!(
            cfg.runtime.shell.as_deref(),
            Some(r"C:\Program Files\PowerShell\7\pwsh.exe")
        );
        assert_eq!(cfg.output.format, Some(OutputFormat::Text));
        assert_eq!(cfg.output.metadata, Some(false));
        assert_eq!(cfg.output.tools, Some(ToolOutputMode::Off));
        assert_eq!(cfg.output.thinking, Some(false));
        assert_eq!(cfg.output.color, Some(ColorChoice::Auto));
        // [provider] defaults are commented out.
        assert_eq!(cfg.provider.api_key, None);
        assert_eq!(cfg.provider.base_url, None);
        assert_eq!(cfg.provider.model, None);
        assert_eq!(cfg.provider.reasoning_effort, None);
        assert_eq!(cfg.provider.max_tokens, None);

        let cfg = parse(&init_template(None)).unwrap();
        assert_eq!(cfg.runtime.shell, None);
    }

    #[test]
    fn write_init_template_creates_and_never_overwrites() {
        let dir = temp_dir("template");
        let path = dir.join("gish.toml");
        assert!(write_init_template(&path, Some("/bin/sh")).unwrap());
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("[provider]"));
        assert!(content.contains("[runtime]"));
        assert!(content.contains("[output]"));
        assert!(content.contains("# api_key = \"sk-...\""));
        assert!(content.contains("shell = \"/bin/sh\""));
        assert!(content.contains("max_turns = 0"));
        assert!(content.contains("format = \"text\""));
        assert!(content.contains("metadata = false"));
        assert!(content.contains("tools = \"off\""));
        assert!(content.contains("thinking = false"));
        assert!(content.contains("color = \"auto\""));
        assert!(!write_init_template(&path, Some("/bin/zsh")).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn write_shell_setting_targets_runtime_and_escapes() {
        let dir = temp_dir("write-shell");
        let path = dir.join("gish.toml");
        fs::write(
            &path,
            "# keep me\n[provider]\nmodel = \"m\"\n\n[runtime]\nmax_turns = 100\nshell = \"bash\"\n# tail\n\n[output]\nformat = \"text\"\n",
        )
        .unwrap();
        write_shell_setting(&path, r"C:\Program Files\Git\bin\bash.exe").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# keep me"));
        assert!(text.contains("max_turns = 100"));
        assert!(text.contains("# tail"));
        assert!(text.contains("[output]"));
        assert!(text.contains(r#"shell = "C:\\Program Files\\Git\\bin\\bash.exe""#));
        let cfg = parse(&text).unwrap();
        assert_eq!(
            cfg.runtime.shell.as_deref(),
            Some(r"C:\Program Files\Git\bin\bash.exe")
        );

        // Insert when [runtime] exists without shell.
        fs::write(
            &path,
            "[runtime]\nmax_turns = 0\n[provider]\nmodel = \"m\"\n",
        )
        .unwrap();
        write_shell_setting(&path, "/bin/bash").unwrap();
        let cfg = parse(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(cfg.runtime.shell.as_deref(), Some("/bin/bash"));
        assert_eq!(cfg.runtime.max_turns, Some(None));

        // Append a [runtime] section when missing.
        fs::write(&path, "[provider]\nmodel = \"m\"\n").unwrap();
        write_shell_setting(&path, "/bin/bash").unwrap();
        let cfg = parse(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(cfg.runtime.shell.as_deref(), Some("/bin/bash"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn project_config_walk_stops_at_git_root() {
        let dir = temp_dir("walk");
        let repo = dir.join("repo");
        let nested = repo.join("a").join("b");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::write(repo.join("gish.toml"), "[provider]\nmodel = \"repo\"\n").unwrap();
        assert_eq!(find_project_config(&nested), Some(repo.join("gish.toml")));

        // A config above the git root must not be picked up.
        let outer = temp_dir("walk-outer");
        let repo2 = outer.join("repo2");
        let nested2 = repo2.join("a");
        fs::create_dir_all(&nested2).unwrap();
        fs::create_dir_all(repo2.join(".git")).unwrap();
        fs::write(outer.join("gish.toml"), "[provider]\nmodel = \"outer\"\n").unwrap();
        assert_eq!(find_project_config(&nested2), None);

        // Legacy `.gish.toml` is no longer recognised.
        fs::write(
            nested.join(".gish.toml"),
            "[provider]\nmodel = \"legacy\"\n",
        )
        .unwrap();
        assert_eq!(find_project_config(&nested), Some(repo.join("gish.toml")));
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(outer).unwrap();
    }

    #[test]
    fn obfuscate_api_key_defaults_true_and_parses_switch() {
        assert!(Config::defaults().runtime.obfuscate_api_key);
        let cfg = parse("[runtime]\nobfuscate_api_key = false\n").unwrap();
        assert_eq!(cfg.runtime.obfuscate_api_key, Some(false));
        let cfg = parse("[runtime]\nobfuscate_api_key = maybe\n");
        assert!(cfg.unwrap_err().contains("obfuscate_api_key"));
        let template = init_template(Some("/bin/sh"));
        assert!(template.contains("obfuscate_api_key = true"));
    }

    #[test]
    fn api_key_source_tracks_file_that_supplied_the_key() {
        let dir = temp_dir("key-source");
        let user = dir.join("user.toml");
        let project = dir.join("project.toml");
        fs::write(&user, "[provider]\napi_key = \"user-key\"\n").unwrap();
        fs::write(&project, "[provider]\nmodel = \"m\"\n").unwrap();
        let loaded = resolve_layered(Some(&project), Some(&user)).unwrap();
        assert_eq!(loaded.source_file, Some(project.clone()));
        assert_eq!(loaded.api_key_source, Some(user));

        let explicit = dir.join("explicit.toml");
        fs::write(&explicit, "[provider]\napi_key = \"k\"\n").unwrap();
        let loaded = resolve_explicit(&explicit).unwrap();
        assert_eq!(loaded.api_key_source, Some(explicit));

        fs::write(&project, "[provider]\nmodel = \"m\"\n").unwrap();
        let loaded = resolve_explicit(&project).unwrap();
        assert_eq!(loaded.api_key_source, None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn write_api_key_preserves_everything_else() {
        let dir = temp_dir("write-key");
        let path = dir.join("gish.toml");
        fs::write(
            &path,
            "# top comment\n[provider]\n# api_key = \"sk-...\"\napi_key = \"sk-plain\"  # my key\nmodel = \"m\"\n\n[runtime]\nshell = \"/bin/sh\"  # keep\nmax_turns = 0\n",
        )
        .unwrap();
        write_api_key(&path, "gish-enc:123:abc").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# top comment"));
        assert!(text.contains("# api_key = \"sk-...\""));
        assert!(
            text.contains("api_key = \"gish-enc:123:abc\"  # my key"),
            "{text}"
        );
        assert!(text.contains("model = \"m\""));
        assert!(text.contains("shell = \"/bin/sh\"  # keep"));
        assert!(text.contains("max_turns = 0"));
        assert!(!text.contains("sk-plain"));

        // Insert after the [provider] header when no active api_key line exists.
        fs::write(&path, "[provider]\n# api_key = \"sk-...\"\nmodel = \"m\"\n").unwrap();
        write_api_key(&path, "gish-enc:1:x").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.starts_with("[provider]\napi_key = \"gish-enc:1:x\"\n"),
            "{text}"
        );
        assert!(text.contains("# api_key = \"sk-...\""));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn enable_tools_defaults_true_and_parses_switch() {
        assert!(Config::defaults().runtime.enable_tools);
        let cfg = parse("[runtime]\nenable_tools = false\n").unwrap();
        assert_eq!(cfg.runtime.enable_tools, Some(false));
        assert!(
            parse("[runtime]\nenable_tools = nope\n")
                .unwrap_err()
                .contains("enable_tools")
        );
        assert!(init_template(Some("/bin/sh")).contains("enable_tools = true"));
    }

    #[test]
    fn repair_defaults_true_and_parses_switches() {
        let defaults = Config::defaults().repair;
        assert!(defaults.invalid_lines);
        assert!(defaults.tool_pairing);
        let cfg = parse("[repair]\ninvalid_lines = false\ntool_pairing = false\n").unwrap();
        assert_eq!(cfg.repair.invalid_lines, Some(false));
        assert_eq!(cfg.repair.tool_pairing, Some(false));
        assert!(
            parse("[repair]\nbogus = true\n")
                .unwrap_err()
                .contains("[repair]")
        );
        assert!(
            parse("[repair]\ninvalid_lines = maybe\n")
                .unwrap_err()
                .contains("invalid_lines")
        );
        let template = init_template(Some("/bin/sh"));
        assert!(template.contains("[repair]"));
        assert!(template.contains("invalid_lines = true"));
        assert!(template.contains("tool_pairing = true"));
    }

    #[test]
    fn repair_switches_follow_layer_precedence() {
        let dir = temp_dir("repair-layers");
        let user = dir.join("user.toml");
        let project = dir.join("project.toml");
        fs::write(&user, "[repair]\ntool_pairing = false\n").unwrap();
        fs::write(&project, "[repair]\ninvalid_lines = false\n").unwrap();
        let loaded = resolve_layered(Some(&project), Some(&user)).unwrap();
        assert!(!loaded.config.repair.invalid_lines);
        assert!(!loaded.config.repair.tool_pairing);
        fs::remove_dir_all(dir).unwrap();
    }
}
