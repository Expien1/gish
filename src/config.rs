//! Configuration loading.
//!
//! Without `--config`: built-in defaults, overlaid by the user config
//! (`$XDG_CONFIG_HOME/gish/config.toml` or `~/.config/gish/config.toml`), then
//! the nearest project `gish.toml` found by walking up from cwd to the git root
//! or filesystem root. With `--config <path>`, only defaults + that file are used
//! (the default gish.toml / user config are not read).

use std::path::{Path, PathBuf};

/// Effective runtime configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Base URL of the OpenAI-compatible API, without `/chat/completions`.
    pub base_url: String,
    /// Model name sent in each request.
    pub model: String,
    /// Optional `reasoning_effort` passed through to the provider.
    pub reasoning_effort: Option<String>,
    /// API key from the config file; `None` when not configured.
    pub api_key: Option<String>,
    /// Maximum completion tokens per request; omitted from requests when `None`.
    pub max_tokens: Option<u32>,
    /// Print token usage to stderr (`-v/--verbose` also enables it).
    pub verbose: bool,
}

/// Built-in default base URL.
pub const DEFAULT_BASE_URL: &str = "https://api.deepseek.com";
/// Built-in default model name.
pub const DEFAULT_MODEL: &str = "deepseek-flash";

/// Default project config file name.
pub const DEFAULT_CONFIG_FILE: &str = "gish.toml";

/// Config template written by `gish --init` when the config file does not exist yet.
pub const INIT_CONFIG_TEMPLATE: &str = r#"# gish configuration (created by `gish --init`)
# Put your API key here; never commit this file if it contains a real key.
api_key = ""
base_url = "https://api.deepseek.com"
model = "deepseek-flash"
# reasoning_effort = "high"   # minimal|low|medium|high|xhigh|max|ultra
# max_tokens = 4096           # optional completion token cap
# verbose = false             # print per-turn token usage to stderr
"#;

/// Values accepted for `reasoning_effort` (all map to a real effort level on DeepSeek).
const REASONING_EFFORTS: &[&str] = &["minimal", "low", "medium", "high", "xhigh", "max", "ultra"];

/// A single config file's fields; `None` means "inherit from lower priority".
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FileConfig {
    /// `base_url` from the file, if present.
    pub base_url: Option<String>,
    /// `model` from the file, if present.
    pub model: Option<String>,
    /// `reasoning_effort` from the file, if present.
    pub reasoning_effort: Option<String>,
    /// `api_key` from the file, if present and non-empty.
    pub api_key: Option<String>,
    /// `max_tokens` from the file, if present.
    pub max_tokens: Option<u32>,
    /// `verbose` from the file, if present.
    pub verbose: Option<bool>,
}

impl Config {
    /// Resolve the effective config using the real process environment.
    ///
    /// When `config_file` is provided it replaces the default project/user
    /// lookup; a missing or malformed explicit file is an error.
    pub fn resolve(config_file: Option<&Path>) -> Result<Config, String> {
        if let Some(path) = config_file {
            return Self::resolve_explicit(path);
        }
        let cwd = std::env::current_dir().map_err(|e| format!("cannot read cwd: {e}"))?;
        let project = find_project_config(&cwd);
        let user = default_user_config_path();
        Self::resolve_layered(project.as_deref(), user.as_deref())
    }

    /// Resolve from defaults plus one explicit config file.
    pub fn resolve_explicit(path: &Path) -> Result<Config, String> {
        let mut cfg = Config::defaults();
        let layer = load_file_required(path)?;
        apply(&mut cfg, layer);
        Ok(cfg)
    }

    /// Resolve config from explicit layer paths (used by tests and `resolve`).
    ///
    /// Missing files are silently skipped; malformed files are errors.
    pub fn resolve_layered(
        project_config: Option<&Path>,
        user_config: Option<&Path>,
    ) -> Result<Config, String> {
        let mut cfg = Config::defaults();
        for path in [user_config, project_config].into_iter().flatten() {
            if let Some(layer) = load_file(path)? {
                apply(&mut cfg, layer);
            }
        }
        Ok(cfg)
    }

    fn defaults() -> Config {
        Config {
            base_url: DEFAULT_BASE_URL.into(),
            model: DEFAULT_MODEL.into(),
            reasoning_effort: None,
            api_key: None,
            max_tokens: None,
            verbose: false,
        }
    }
}

fn apply(cfg: &mut Config, layer: FileConfig) {
    if let Some(v) = layer.base_url {
        cfg.base_url = v;
    }
    if let Some(v) = layer.model {
        cfg.model = v;
    }
    if let Some(v) = layer.reasoning_effort {
        cfg.reasoning_effort = Some(v);
    }
    if let Some(v) = layer.api_key {
        cfg.api_key = Some(v);
    }
    if let Some(v) = layer.max_tokens {
        cfg.max_tokens = Some(v);
    }
    if let Some(v) = layer.verbose {
        cfg.verbose = v;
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

/// Parse the minimal TOML subset gish supports: `key = "string"` / `bool` / `integer`
/// lines and `#` comments.
pub fn parse(text: &str) -> Result<FileConfig, String> {
    let mut cfg = FileConfig::default();
    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        let (key, raw_value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {line_no}: expected `key = value`"))?;
        let key = key.trim();
        let raw_value = raw_value.trim();
        match key {
            "base_url" | "model" | "reasoning_effort" | "api_key" => {
                let value = parse_string(raw_value)
                    .ok_or_else(|| format!("line {line_no}: value must be a quoted string"))?;
                match key {
                    "base_url" => {
                        if value.is_empty() {
                            return Err(format!("line {line_no}: base_url must not be empty"));
                        }
                        cfg.base_url = Some(value);
                    }
                    "model" => {
                        if value.is_empty() {
                            return Err(format!("line {line_no}: model must not be empty"));
                        }
                        cfg.model = Some(value);
                    }
                    "reasoning_effort" => {
                        if !REASONING_EFFORTS.contains(&value.as_str()) {
                            return Err(format!(
                                "line {line_no}: invalid reasoning_effort `{value}` (expected one of: {})",
                                REASONING_EFFORTS.join(", ")
                            ));
                        }
                        cfg.reasoning_effort = Some(value);
                    }
                    "api_key" => {
                        // Empty string means "not configured" so the generated template
                        // loads cleanly and reports `api_key not set in config`.
                        cfg.api_key = if value.trim().is_empty() {
                            None
                        } else {
                            Some(value)
                        };
                    }
                    _ => unreachable!(),
                }
            }
            "verbose" => {
                cfg.verbose = Some(match raw_value {
                    "true" => true,
                    "false" => false,
                    other => {
                        return Err(format!(
                            "line {line_no}: verbose must be `true` or `false`, got `{other}`"
                        ))
                    }
                });
            }
            "max_tokens" => {
                let value: u32 = raw_value.parse().map_err(|_| {
                    format!("line {line_no}: max_tokens must be a positive integer")
                })?;
                if value == 0 {
                    return Err(format!("line {line_no}: max_tokens must be >= 1"));
                }
                cfg.max_tokens = Some(value);
            }
            other => return Err(format!("line {line_no}: unknown key `{other}`")),
        }
    }
    Ok(cfg)
}

/// Write the initial config template to `path`. Returns `Ok(false)` (leaving the
/// file untouched) when it already exists.
pub fn write_init_template(path: &Path) -> Result<bool, String> {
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
    file.write_all(INIT_CONFIG_TEMPLATE.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(true)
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
    // Reject unescaped quotes; support basic escapes `\"` and `\\`.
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

/// Walk up from `cwd` looking for `gish.toml`, stopping at the git root (inclusive)
/// or the filesystem root.
pub fn find_project_config(cwd: &Path) -> Option<PathBuf> {
    let mut dir = Some(cwd);
    while let Some(current) = dir {
        let candidate = current.join("gish.toml");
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
        let cfg = Config::resolve_layered(None, None).unwrap();
        assert_eq!(cfg.base_url, DEFAULT_BASE_URL);
        assert_eq!(cfg.model, DEFAULT_MODEL);
        assert_eq!(cfg.reasoning_effort, None);
        assert_eq!(cfg.api_key, None);
        assert_eq!(cfg.max_tokens, None);
        assert!(!cfg.verbose);
    }

    #[test]
    fn layered_override_order() {
        let dir = temp_dir("layers");
        let user = dir.join("user.toml");
        let project = dir.join("project.toml");
        fs::write(
            &user,
            "base_url = \"https://user.example\"\nmodel = \"user-model\"\nreasoning_effort = \"medium\"\napi_key = \"user-key\"\nmax_tokens = 512\nverbose = true\n",
        )
        .unwrap();
        fs::write(
            &project,
            "model = \"project-model\"\napi_key = \"project-key\"\n",
        )
        .unwrap();

        let cfg = Config::resolve_layered(Some(&project), Some(&user)).unwrap();
        assert_eq!(cfg.base_url, "https://user.example");
        assert_eq!(cfg.model, "project-model");
        assert_eq!(cfg.reasoning_effort.as_deref(), Some("medium"));
        assert_eq!(cfg.api_key.as_deref(), Some("project-key"));
        assert_eq!(cfg.max_tokens, Some(512));
        assert!(cfg.verbose);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn explicit_config_ignores_layered_lookup() {
        let dir = temp_dir("explicit");
        let explicit = dir.join("other.toml");
        fs::write(&explicit, "model = \"other-model\"\napi_key = \"k\"\n").unwrap();
        let cfg = Config::resolve_explicit(&explicit).unwrap();
        assert_eq!(cfg.model, "other-model");
        assert_eq!(cfg.api_key.as_deref(), Some("k"));
        assert_eq!(cfg.base_url, DEFAULT_BASE_URL);

        let missing = dir.join("missing.toml");
        let err = Config::resolve_explicit(&missing).unwrap_err();
        assert!(err.contains("config file not found"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_file_is_silently_ignored() {
        let dir = temp_dir("missing");
        let missing = dir.join("nope.toml");
        let cfg = Config::resolve_layered(Some(&missing), Some(&missing)).unwrap();
        assert_eq!(cfg.base_url, DEFAULT_BASE_URL);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_values_and_keys_are_errors() {
        assert!(parse("model = \"ok\"\nunknown = \"x\"\n").is_err());
        assert!(parse("reasoning_effort = \"extreme\"\n").is_err());
        assert!(parse("model = unquoted\n").is_err());
        assert!(parse("base_url = \"\"\n").is_err());
        assert!(parse("verbose = maybe\n").is_err());
        assert!(parse("max_tokens = 0\n").is_err());
        assert!(parse("max_tokens = \"10\"\n").is_err());
        assert!(parse("just garbage\n").is_err());
    }

    #[test]
    fn api_key_parses_and_empty_means_unset() {
        let cfg = parse("api_key = \"sk-test\"\n").unwrap();
        assert_eq!(cfg.api_key.as_deref(), Some("sk-test"));
        let cfg = parse("api_key = \"\"\n").unwrap();
        assert_eq!(cfg.api_key, None);
    }

    #[test]
    fn verbose_and_max_tokens_parse() {
        let cfg = parse("verbose = true\nmax_tokens = 2048\n").unwrap();
        assert_eq!(cfg.verbose, Some(true));
        assert_eq!(cfg.max_tokens, Some(2048));
        let cfg = parse("verbose = false\n").unwrap();
        assert_eq!(cfg.verbose, Some(false));
    }

    #[test]
    fn init_template_is_validation_safe() {
        let cfg = parse(INIT_CONFIG_TEMPLATE).unwrap();
        assert_eq!(cfg.api_key, None);
        assert_eq!(cfg.base_url.as_deref(), Some(DEFAULT_BASE_URL));
        assert_eq!(cfg.model.as_deref(), Some(DEFAULT_MODEL));
        assert_eq!(cfg.verbose, None);
        assert_eq!(cfg.max_tokens, None);
    }

    #[test]
    fn write_init_template_creates_and_never_overwrites() {
        let dir = temp_dir("template");
        let path = dir.join("gish.toml");
        assert!(write_init_template(&path).unwrap());
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("api_key = \"\""));
        assert!(!write_init_template(&path).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn comments_and_blank_lines_allowed() {
        let cfg = parse("# comment\n\nmodel = \"m\" # trailing\n").unwrap();
        assert_eq!(cfg.model.as_deref(), Some("m"));
    }

    #[test]
    fn project_config_walk_stops_at_git_root() {
        let dir = temp_dir("walk");
        let repo = dir.join("repo");
        let nested = repo.join("a").join("b");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::write(repo.join("gish.toml"), "model = \"repo\"\n").unwrap();
        assert_eq!(find_project_config(&nested), Some(repo.join("gish.toml")));

        // A config above the git root must not be picked up.
        let outer = temp_dir("walk-outer");
        let repo2 = outer.join("repo2");
        let nested2 = repo2.join("a");
        fs::create_dir_all(&nested2).unwrap();
        fs::create_dir_all(repo2.join(".git")).unwrap();
        fs::write(outer.join("gish.toml"), "model = \"outer\"\n").unwrap();
        assert_eq!(find_project_config(&nested2), None);

        // Legacy `.gish.toml` is no longer recognised.
        fs::write(nested.join(".gish.toml"), "model = \"legacy\"\n").unwrap();
        assert_eq!(find_project_config(&nested), Some(repo.join("gish.toml")));
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(outer).unwrap();
    }
}
