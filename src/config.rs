//! Configuration loading.
//!
//! Config files group keys into two TOML tables:
//! `[provider]` (`api_key`, `base_url`, `model`, `reasoning_effort`, `max_tokens`)
//! and `[gish]` (`shell`, `verbose`).
//!
//! Without `--config`: built-in defaults, overlaid by the user config
//! (`$XDG_CONFIG_HOME/gish/config.toml` or `~/.config/gish/config.toml`), then
//! the nearest project `gish.toml` found by walking up from cwd to the git root
//! or filesystem root. With `--config <path>`, only defaults + that file are used.

use std::path::{Path, PathBuf};

/// Default project config file name.
pub const DEFAULT_CONFIG_FILE: &str = "gish.toml";

/// Built-in default base URL.
pub const DEFAULT_BASE_URL: &str = "https://api.deepseek.com";
/// Built-in default model name.
pub const DEFAULT_MODEL: &str = "deepseek-flash";

/// Values accepted for `reasoning_effort` (all map to a real effort level on DeepSeek).
const REASONING_EFFORTS: &[&str] = &["minimal", "low", "medium", "high", "xhigh", "max", "ultra"];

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

/// gish runtime settings (`[gish]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GishConfig {
    /// Explicit shell path or executable name; `None` means auto-detect.
    pub shell: Option<PathBuf>,
    /// Print per-turn token usage and summary to stderr (same as `-v`).
    pub verbose: bool,
    /// Print each model tool call to stderr.
    pub show_tool_calls: bool,
    /// Print each tool result to stderr.
    pub show_tool_results: bool,
    /// Maximum provider turns per run; `None` means unlimited.
    pub max_turns: Option<u32>,
}

/// Effective runtime configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Provider-related settings.
    pub provider: ProviderConfig,
    /// gish runtime settings.
    pub gish: GishConfig,
}

/// Effective config plus the file that provided the highest-priority layer
/// (used to persist an auto-detected shell path back into the config file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedConfig {
    /// Effective configuration.
    pub config: Config,
    /// Highest-priority existing config file, if any.
    pub source_file: Option<PathBuf>,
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
            gish: GishConfig {
                shell: None,
                verbose: false,
                show_tool_calls: false,
                show_tool_results: false,
                max_turns: None,
            },
        }
    }
}

/// A single config file's fields; `None` means "inherit from lower priority".
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FileConfig {
    /// Fields from `[provider]`.
    pub provider: ProviderFile,
    /// Fields from `[gish]`.
    pub gish: GishFile,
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

/// One config file's `[gish]` fields.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GishFile {
    /// `shell` from the file, if present and non-empty.
    pub shell: Option<String>,
    /// `verbose` from the file, if present.
    pub verbose: Option<bool>,
    /// `show_tool_calls` from the file, if present.
    pub show_tool_calls: Option<bool>,
    /// `show_tool_results` from the file, if present.
    pub show_tool_results: Option<bool>,
    /// `max_turns` from the file: `None` = not specified, `Some(None)` = unlimited (0), `Some(Some(n))` = limit n.
    pub max_turns: Option<Option<u32>>,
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
    apply(&mut config, layer);
    Ok(LoadedConfig {
        config,
        source_file: Some(path.to_path_buf()),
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
    for path in [user_config, project_config].into_iter().flatten() {
        if let Some(layer) = load_file(path)? {
            apply(&mut config, layer);
            source_file = Some(path.to_path_buf());
        }
    }
    Ok(LoadedConfig {
        config,
        source_file,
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
    let g = layer.gish;
    if let Some(v) = g.shell {
        config.gish.shell = Some(PathBuf::from(v));
    }
    if let Some(v) = g.verbose {
        config.gish.verbose = v;
    }
    if let Some(v) = g.show_tool_calls {
        config.gish.show_tool_calls = v;
    }
    if let Some(v) = g.show_tool_results {
        config.gish.show_tool_results = v;
    }
    if let Some(v) = g.max_turns {
        config.gish.max_turns = v;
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
    Gish,
}

/// Parse the minimal TOML subset gish supports: `[provider]` / `[gish]` tables
/// with `key = "string"` / `true|false` / positive integer values and `#` comments.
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
                "gish" => Section::Gish,
                other => {
                    return Err(format!(
                        "line {line_no}: unknown section `[{other}]` (expected [provider] or [gish])"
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
                "line {line_no}: key `{key}` must be inside [provider] or [gish]"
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
                            // Empty string means "not configured" so the generated template
                            // loads cleanly and reports `api_key not set in config`.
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
            Section::Gish => match key {
                "shell" => {
                    let value = parse_string(raw_value)
                        .ok_or_else(|| format!("line {line_no}: value must be a quoted string"))?;
                    cfg.gish.shell = if value.trim().is_empty() {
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
                    cfg.gish.max_turns = Some(if value == 0 { None } else { Some(value) });
                }
                "verbose" | "show_tool_calls" | "show_tool_results" => {
                    let flag = match raw_value {
                        "true" => true,
                        "false" => false,
                        other => {
                            return Err(format!(
                                "line {line_no}: {key} must be `true` or `false`, got `{other}`"
                            ));
                        }
                    };
                    match key {
                        "verbose" => cfg.gish.verbose = Some(flag),
                        "show_tool_calls" => cfg.gish.show_tool_calls = Some(flag),
                        "show_tool_results" => cfg.gish.show_tool_results = Some(flag),
                        _ => unreachable!(),
                    }
                }
                other => return Err(format!("line {line_no}: unknown key `{other}` in [gish]")),
            },
        }
    }
    Ok(cfg)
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
/// `[gish]` defaults are written out explicitly because they are gish's own
/// runtime defaults. `[provider]` values are commented out to signal they are
/// provider-side options (gish has built-in fallbacks when omitted).
pub fn init_template(shell_path: Option<&str>) -> String {
    let shell_line = match shell_path {
        Some(path) => format!("shell = \"{}\"", escape_toml_string(path)),
        None => "shell = \"\"".to_string(),
    };
    format!(
        r#"# gish configuration (created by `gish --init`)

# gish runtime defaults (explicitly filled in).
[gish]
{shell_line}  # shell executable; auto-detected and pinned to an absolute path
verbose = false                       # print per-turn usage and run summary to stderr
show_tool_calls = false               # print each model tool call to stderr
show_tool_results = false             # print each tool result to stderr
max_turns = 0                         # max provider turns per run; 0 = unlimited

# Provider options: these are provider-side settings, not gish runtime defaults.
# gish has built-in fallbacks for base_url/model when omitted; uncomment to override.
[provider]
# api_key = "sk-..."                  # required to run the agent; fill it in manually
# base_url = "{DEFAULT_BASE_URL}"
# model = "{DEFAULT_MODEL}"
# reasoning_effort = "high"           # minimal|low|medium|high|xhigh|max|ultra
# max_tokens = 4096                   # optional completion token cap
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

/// Persist `shell = "<path>"` under `[gish]` in an existing config file,
/// preserving all other lines, comments and formatting.
pub fn write_shell_setting(path: &Path, shell_path: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let new_line = format!("shell = \"{}\"", escape_toml_string(shell_path));
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut section: Option<String> = None;
    let mut gish_header: Option<usize> = None;
    let mut replaced = false;
    for (i, line) in lines.iter_mut().enumerate() {
        let code = strip_comment(line).trim();
        if code.starts_with('[') && code.ends_with(']') {
            section = Some(code[1..code.len() - 1].trim().to_string());
            if section.as_deref() == Some("gish") {
                gish_header = Some(i);
            }
            continue;
        }
        if section.as_deref() == Some("gish")
            && let Some((key, _)) = code.split_once('=')
            && key.trim() == "shell"
        {
            *line = new_line.clone();
            replaced = true;
            break;
        }
    }
    if !replaced {
        match gish_header {
            Some(idx) => lines.insert(idx + 1, new_line),
            None => {
                lines.push("[gish]".into());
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
        assert!(!cfg.gish.verbose);
        assert!(!cfg.gish.show_tool_calls);
        assert!(!cfg.gish.show_tool_results);
        assert_eq!(cfg.gish.max_turns, None);
        assert_eq!(cfg.gish.shell, None);
        assert_eq!(loaded.source_file, None);
    }

    #[test]
    fn layered_override_order() {
        let dir = temp_dir("layers");
        let user = dir.join("user.toml");
        let project = dir.join("project.toml");
        fs::write(
            &user,
            "[provider]\nbase_url = \"https://user.example\"\nmodel = \"user-model\"\nreasoning_effort = \"medium\"\napi_key = \"user-key\"\nmax_tokens = 512\n[gish]\nverbose = true\nshow_tool_calls = true\nmax_turns = 100\nshell = \"user-shell\"\n",
        )
        .unwrap();
        fs::write(
            &project,
            "[provider]\nmodel = \"project-model\"\napi_key = \"project-key\"\n[gish]\nmax_turns = 0\nshell = \"project-shell\"\n",
        )
        .unwrap();

        let loaded = resolve_layered(Some(&project), Some(&user)).unwrap();
        let cfg = loaded.config;
        assert_eq!(cfg.provider.base_url, "https://user.example");
        assert_eq!(cfg.provider.model, "project-model");
        assert_eq!(cfg.provider.reasoning_effort.as_deref(), Some("medium"));
        assert_eq!(cfg.provider.api_key.as_deref(), Some("project-key"));
        assert_eq!(cfg.provider.max_tokens, Some(512));
        assert!(cfg.gish.verbose);
        assert!(cfg.gish.show_tool_calls);
        assert!(!cfg.gish.show_tool_results);
        assert_eq!(
            cfg.gish.max_turns, None,
            "project max_turns=0 overrides user limit to unlimited"
        );
        assert_eq!(cfg.gish.shell, Some(PathBuf::from("project-shell")));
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
        assert!(parse("[gish]\nunknown = \">\"\n").is_err());
        assert!(parse("[other]\nmodel = \"ok\"\n").is_err());
        assert!(parse("model = \"ok\"\n").is_err()); // must be inside a section
        assert!(parse("[provider]\nreasoning_effort = \"extreme\"\n").is_err());
        assert!(parse("[provider]\nmodel = unquoted\n").is_err());
        assert!(parse("[provider]\nbase_url = \"\"\n").is_err());
        assert!(parse("[gish]\nverbose = maybe\n").is_err());
        assert!(parse("[gish]\nshell = bash\n").is_err());
        assert!(parse("[provider]\nmax_tokens = 0\n").is_err());
        assert!(parse("[provider]\nmax_tokens = \"10\"\n").is_err());
        assert!(parse("[gish]\nmax_turns = -1\n").is_err());
        assert!(parse("[gish]\nmax_turns = \"10\"\n").is_err());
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
        let cfg = parse("[gish]\nmax_turns = 100\n").unwrap();
        assert_eq!(cfg.gish.max_turns, Some(Some(100)));
        let cfg = parse("[gish]\nmax_turns = 0\n").unwrap();
        assert_eq!(cfg.gish.max_turns, Some(None));
        let cfg = parse("[gish]\n").unwrap();
        assert_eq!(cfg.gish.max_turns, None);
    }

    #[test]
    fn verbose_display_flags_and_max_tokens_parse() {
        let cfg = parse(
            "[gish]\nverbose = true\nshow_tool_calls = true\nshow_tool_results = false\n[provider]\nmax_tokens = 2048\n",
        )
        .unwrap();
        assert_eq!(cfg.gish.verbose, Some(true));
        assert_eq!(cfg.gish.show_tool_calls, Some(true));
        assert_eq!(cfg.gish.show_tool_results, Some(false));
        assert_eq!(cfg.provider.max_tokens, Some(2048));
        let cfg = parse("[gish]\nverbose = false\n").unwrap();
        assert_eq!(cfg.gish.verbose, Some(false));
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
        // [gish] defaults are active and explicit.
        assert_eq!(cfg.gish.verbose, Some(false));
        assert_eq!(cfg.gish.show_tool_calls, Some(false));
        assert_eq!(cfg.gish.show_tool_results, Some(false));
        assert_eq!(cfg.gish.max_turns, Some(None));
        assert_eq!(
            cfg.gish.shell.as_deref(),
            Some(r"C:\Program Files\PowerShell\7\pwsh.exe")
        );
        // [provider] defaults are commented out (except api_key only when supplied).
        assert_eq!(cfg.provider.api_key, None);
        assert_eq!(cfg.provider.base_url, None);
        assert_eq!(cfg.provider.model, None);
        assert_eq!(cfg.provider.reasoning_effort, None);
        assert_eq!(cfg.provider.max_tokens, None);

        let cfg = parse(&init_template(None)).unwrap();
        assert_eq!(cfg.gish.shell, None);
    }

    #[test]
    fn write_init_template_creates_and_never_overwrites() {
        let dir = temp_dir("template");
        let path = dir.join("gish.toml");
        assert!(write_init_template(&path, Some("/bin/sh")).unwrap());
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("[provider]"));
        assert!(content.contains("[gish]"));
        assert!(content.contains("# api_key = \"sk-...\""));
        assert!(content.contains("shell = \"/bin/sh\""));
        assert!(content.contains("verbose = false"));
        assert!(content.contains("show_tool_calls = false"));
        assert!(content.contains("show_tool_results = false"));
        assert!(!write_init_template(&path, Some("/bin/zsh")).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn write_shell_setting_replaces_or_inserts_and_escapes() {
        let dir = temp_dir("write-shell");
        let path = dir.join("gish.toml");
        fs::write(
            &path,
            "# keep me\n[provider]\nmodel = \"m\"\n\n[gish]\nverbose = true\nshell = \"bash\"\n# tail\n",
        )
        .unwrap();
        write_shell_setting(&path, r"C:\Program Files\Git\bin\bash.exe").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# keep me"));
        assert!(text.contains("verbose = true"));
        assert!(text.contains("# tail"));
        assert!(text.contains(r#"shell = "C:\\Program Files\\Git\\bin\\bash.exe""#));
        let cfg = parse(&text).unwrap();
        assert_eq!(
            cfg.gish.shell.as_deref(),
            Some(r"C:\Program Files\Git\bin\bash.exe")
        );

        // Insert when [gish] exists without shell.
        fs::write(
            &path,
            "[gish]\nverbose = false\n[provider]\nmodel = \"m\"\n",
        )
        .unwrap();
        write_shell_setting(&path, "/bin/bash").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let cfg = parse(&text).unwrap();
        assert_eq!(cfg.gish.shell.as_deref(), Some("/bin/bash"));
        assert_eq!(cfg.gish.verbose, Some(false));

        // Append a [gish] section when missing.
        fs::write(&path, "[provider]\nmodel = \"m\"\n").unwrap();
        write_shell_setting(&path, "/bin/bash").unwrap();
        let cfg = parse(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(cfg.gish.shell.as_deref(), Some("/bin/bash"));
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
}
