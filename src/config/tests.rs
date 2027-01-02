//! Unit tests for configuration parsing, resolution, and writing.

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
fn color_choice_parses() {
    assert_eq!(ColorChoice::from_str("auto").unwrap(), ColorChoice::Auto);
    assert_eq!(
        ColorChoice::from_str("always").unwrap(),
        ColorChoice::Always
    );
    assert_eq!(ColorChoice::from_str("never").unwrap(), ColorChoice::Never);
    assert!(ColorChoice::from_str("sometimes").is_err());
}

#[test]
fn defaults_when_no_files() {
    let loaded = resolve_layered(None, None).unwrap();
    let cfg = loaded.config;
    assert_eq!(cfg.provider.base_url, "");
    assert_eq!(cfg.provider.model, "");
    assert_eq!(cfg.provider.api_key, None);
    assert_eq!(cfg.runtime.max_turns, Some(1024));
    assert_eq!(cfg.runtime.max_tool_result_chars, 20_000);
    assert_eq!(cfg.runtime.shell, None);
    assert_eq!(cfg.output.format, OutputFormat::Text);
    assert!(!cfg.output.metadata);
    assert_eq!(cfg.output.tools, ToolOutputMode::Off);
    assert!(!cfg.output.thinking);
    assert_eq!(cfg.output.color, ColorChoice::Auto);
    assert!(!cfg.output.stream);
    assert_eq!(loaded.source_file, None);
}

#[test]
fn layered_override_order() {
    let dir = temp_dir("layers");
    let user = dir.join("user.toml");
    let project = dir.join("project.toml");
    fs::write(
        &user,
        "[provider]\nbase_url = \"https://user.example\"\nmodel = \"user-model\"\napi_key = \"user-key\"\n[runtime]\nmax_turns = 100\nshell = \"user-shell\"\n[output]\nformat = \"json\"\nmetadata = true\ntools = \"all\"\nthinking = true\ncolor = \"always\"\n",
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
    assert_eq!(cfg.provider.api_key.as_deref(), Some("project-key"));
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
    assert_eq!(loaded.config.provider.base_url, "");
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
    assert_eq!(loaded.config.provider.base_url, "");
    assert_eq!(loaded.source_file, None);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_values_and_keys_are_errors() {
    // Unknown [provider] keys are passthrough, not errors.
    let cfg = parse("[provider]\nmodel = \"ok\"\nunknown = \"x\"\n").unwrap();
    assert_eq!(cfg.provider.body_extras["unknown"], serde_json::json!("x"));
    assert!(parse("[runtime]\nunknown = 1\n").is_err());
    assert!(parse("[output]\nunknown = true\n").is_err());
    assert!(parse("[gish]\nshell = \"bash\"\n").is_err()); // legacy section removed
    assert!(parse("[other]\nmodel = \"ok\"\n").is_err());
    assert!(parse("model = \"ok\"\n").is_err());
    assert!(parse("[provider]\nmodel = unquoted\n").is_err());
    // Empty required strings mean "not configured" (runtime rejects them).
    let cfg = parse("[provider]\nbase_url = \"\"\nmodel = \"\"\n").unwrap();
    assert_eq!(cfg.provider.base_url, None);
    assert_eq!(cfg.provider.model, None);
    assert!(parse("[runtime]\nmax_turns = -1\n").is_err());
    assert!(parse("[runtime]\nmax_turns = \"10\"\n").is_err());
    assert!(parse("[output]\nformat = \"xml\"\n").is_err());
    assert!(parse("[output]\ntools = \"call\"\n").is_err());
    assert!(parse("[output]\nthinking = maybe\n").is_err());
    assert!(parse("[output]\ncolor = \"sometimes\"\n").is_err());
    assert!(parse("just garbage\n").is_err());
    assert!(parse("[provider\nmodel = \"x\"\n").is_err());
    // Unsupported value syntax is rejected with a clear error.
    assert!(parse("[provider]\nthinking = { type = \"enabled\" ").is_err());
    assert!(parse("[provider]\ntemperature = nan\n").is_err());
    assert!(parse("[provider]\ntop_p = 1e999\n").is_err());
    assert!(parse("[provider]\nstop = ['a']\n").is_err());
    assert!(parse("[provider]\na.b = 1\n").is_err());
    assert!(parse("[provider]\nheaders = { X = 1 }\n").is_err());
    assert!(parse("[provider]\nheaders = { \"bad name\" = \"v\" }\n").is_err());
    assert!(parse("[provider]\nheaders = { X = \"a\\nb\" }\n").is_err());
    assert!(parse("[provider]\nmodel = \"m\"\nmodel = \"m2\"\n").is_err());
    assert!(parse("[provider]\nthinking = { type = \"enabled\", type = \"disabled\" }\n").is_err());
    assert!(parse("[provider.headers]\nX = \"v\"\n").is_err());
}

#[test]
fn passthrough_values_parse_into_json() {
    let cfg = parse(
        "[provider]\nthinking = { type = \"enabled\", clear_thinking = false }\nenable_thinking = true\ntemperature = 0.7\ntop_p = 0.95\nmax_completion_tokens = 2048\nstop = [\"###\", \"END\"]\nseed = -1\n\"x-flag\" = \"on\"\n",
    )
    .unwrap();
    let extras = &cfg.provider.body_extras;
    assert_eq!(
        extras["thinking"],
        serde_json::json!({"type": "enabled", "clear_thinking": false})
    );
    assert_eq!(extras["enable_thinking"], serde_json::json!(true));
    assert_eq!(extras["temperature"], serde_json::json!(0.7));
    assert_eq!(extras["top_p"], serde_json::json!(0.95));
    assert_eq!(extras["max_completion_tokens"], serde_json::json!(2048));
    assert_eq!(extras["stop"], serde_json::json!(["###", "END"]));
    assert_eq!(extras["seed"], serde_json::json!(-1));
    assert_eq!(extras["x-flag"], serde_json::json!("on"));
}

#[test]
fn endpoint_override_parses_and_empty_means_unset() {
    let cfg =
        parse("[provider]\nendpoint = \"https://example.test/v1/chat/completions\"\n").unwrap();
    assert_eq!(
        cfg.provider.endpoint.as_deref(),
        Some("https://example.test/v1/chat/completions")
    );
    let cfg = parse("[provider]\nendpoint = \"\"\n").unwrap();
    assert_eq!(cfg.provider.endpoint, None);
    assert!(parse("[provider]\nendpoint = 1\n").is_err());
}

#[test]
fn headers_parse_and_gish_owned_headers_are_filtered_with_warning() {
    let cfg = parse("[provider]\nheaders = { \"X-Custom\" = \"v\", Authorization = \"Bearer x\", \"content-type\" = \"text/plain\" }\n").unwrap();
    assert_eq!(cfg.provider.headers["X-Custom"], "v");
    assert_eq!(cfg.provider.headers["Authorization"], "Bearer x");
    assert_eq!(cfg.provider.headers["content-type"], "text/plain");

    let dir = temp_dir("headers-filter");
    let path = dir.join("gish.toml");
    fs::write(
        &path,
        "[provider]\nheaders = { \"X-Custom\" = \"v\", Authorization = \"Bearer x\", \"Content-Type\" = \"text/plain\" }\n",
    )
    .unwrap();
    let loaded = resolve_explicit(&path).unwrap();
    assert_eq!(loaded.config.provider.headers.len(), 1);
    assert_eq!(loaded.config.provider.headers["X-Custom"], "v");
    assert_eq!(loaded.warnings.len(), 2, "{:?}", loaded.warnings);
    assert!(
        loaded
            .warnings
            .iter()
            .any(|w| w.contains("`Authorization`"))
    );
    assert!(loaded.warnings.iter().any(|w| w.contains("`Content-Type`")));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn gish_owned_keys_warn_and_are_not_passed_through() {
    let cfg = parse(
        "[provider]\nstream = true\ntools = []\nmessages = []\ntool_choice = \"none\"\nthinking = { type = \"enabled\" }\n",
    )
    .unwrap();
    assert_eq!(cfg.provider.body_extras.len(), 1);
    assert!(cfg.provider.body_extras.contains_key("thinking"));
    let mut ignored = cfg.provider.ignored_keys.clone();
    ignored.sort();
    assert_eq!(
        ignored,
        vec![
            "messages".to_string(),
            "stream".to_string(),
            "tool_choice".to_string(),
            "tools".to_string(),
        ]
    );
}

#[test]
fn provider_warnings_dedupe_and_flag_stream_options() {
    let dir = temp_dir("warnings");
    let path = dir.join("gish.toml");
    fs::write(
        &path,
        "[provider]\nstream = true\nstream_options = { include_usage = true }\n",
    )
    .unwrap();
    let loaded = resolve_explicit(&path).unwrap();
    assert_eq!(loaded.warnings.len(), 2, "{:?}", loaded.warnings);
    assert!(loaded.warnings.iter().any(|w| w.contains("`stream`")));
    assert!(
        loaded
            .warnings
            .iter()
            .any(|w| w.contains("`stream_options`"))
    );
    // Dedupe across layers: user + project both ignoring `stream` -> one warning.
    let project = dir.join("project.toml");
    fs::write(&project, "[provider]\nstream = true\n").unwrap();
    let user = dir.join("user.toml");
    fs::write(&user, "[provider]\nstream = true\n").unwrap();
    let loaded = resolve_layered(Some(&project), Some(&user)).unwrap();
    assert_eq!(loaded.warnings.len(), 1, "{:?}", loaded.warnings);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn passthrough_merges_per_key_across_layers_with_shallow_replacement() {
    let dir = temp_dir("passthrough-layers");
    let user = dir.join("user.toml");
    let project = dir.join("project.toml");
    fs::write(
        &user,
        "[provider]\nthinking = { type = \"enabled\", clear_thinking = true }\nstop = [\"a\"]\nheaders = { \"X-A\" = \"user\" }\n",
    )
    .unwrap();
    fs::write(
        &project,
        "[provider]\nthinking = { type = \"disabled\" }\nheaders = { \"X-A\" = \"project\", \"X-B\" = \"b\" }\n",
    )
    .unwrap();
    let loaded = resolve_layered(Some(&project), Some(&user)).unwrap();
    let p = &loaded.config.provider;
    // Shallow replacement of the nested object; sibling keys are kept.
    assert_eq!(
        p.body_extras["thinking"],
        serde_json::json!({"type": "disabled"})
    );
    assert_eq!(p.body_extras["stop"], serde_json::json!(["a"]));
    assert_eq!(p.headers["X-A"], "project");
    assert_eq!(p.headers["X-B"], "b");
    fs::remove_dir_all(dir).unwrap();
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
fn max_tool_result_chars_parses_and_rejects_invalid() {
    assert_eq!(Config::defaults().runtime.max_tool_result_chars, 20_000);
    let cfg = parse("[runtime]\nmax_tool_result_chars = 1000\n").unwrap();
    assert_eq!(cfg.runtime.max_tool_result_chars, Some(1000));
    let cfg = parse("[runtime]\nmax_tool_result_chars = 0\n").unwrap();
    assert_eq!(cfg.runtime.max_tool_result_chars, Some(0));
    let cfg = parse("[runtime]\n").unwrap();
    assert_eq!(cfg.runtime.max_tool_result_chars, None);
    for bad in ["-1", "\"1000\"", "maybe"] {
        let err = parse(&format!("[runtime]\nmax_tool_result_chars = {bad}\n")).unwrap_err();
        assert!(err.contains("max_tool_result_chars"), "{err}");
        assert!(err.contains("0 (unlimited) or a positive integer"), "{err}");
    }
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
    let cfg =
        parse("[output]\nformat = \"text\"\nmetadata = false\ntools = \"off\"\nthinking = false\n")
            .unwrap();
    assert_eq!(cfg.output.format, Some(OutputFormat::Text));
    assert_eq!(cfg.output.metadata, Some(false));
    assert_eq!(cfg.output.tools, Some(ToolOutputMode::Off));
    assert_eq!(cfg.output.thinking, Some(false));
    let cfg = parse("[output]\ntools = \"all\"\n").unwrap();
    assert_eq!(cfg.output.tools, Some(ToolOutputMode::All));
    let cfg = parse("[output]\ncolor = \"never\"\n").unwrap();
    assert_eq!(cfg.output.color, Some(ColorChoice::Never));
    let cfg = parse("[output]\nstream = true\n").unwrap();
    assert_eq!(cfg.output.stream, Some(true));
    assert!(parse("[output]\nstream = maybe\n").is_err());
    let cfg = parse("[output]\nformat = \"jsonl\"\n").unwrap();
    assert_eq!(cfg.output.format, Some(OutputFormat::Jsonl));
    let err = parse("[output]\nformat = \"yaml\"\n").unwrap_err();
    assert!(err.contains("expected `text`, `json`, or `jsonl`"), "{err}");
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
    assert_eq!(cfg.runtime.max_turns, Some(Some(1024)));
    assert_eq!(cfg.runtime.max_tool_result_chars, Some(20_000));
    assert_eq!(
        cfg.runtime.shell.as_deref(),
        Some(r"C:\Program Files\PowerShell\7\pwsh.exe")
    );
    assert_eq!(cfg.output.format, Some(OutputFormat::Text));
    assert_eq!(cfg.output.metadata, Some(false));
    assert_eq!(cfg.output.tools, Some(ToolOutputMode::Off));
    assert_eq!(cfg.output.thinking, Some(false));
    assert_eq!(cfg.output.color, Some(ColorChoice::Auto));
    assert_eq!(cfg.output.stream, Some(false));
    assert!(text.contains("stream = false"));
    assert!(text.contains("text | json | jsonl"));
    assert!(text.contains("max_turns = 1024"));
    assert!(text.contains("max_tool_result_chars = 20000"));
    assert_eq!(cfg.runtime.save_context, Some(true));
    // [provider] has active empty required fields (parse as unset).
    assert_eq!(cfg.provider.api_key, None);
    assert_eq!(cfg.provider.base_url, None);
    assert_eq!(cfg.provider.model, None);
    assert!(text.contains("api_key = \"\""));
    assert!(text.contains("base_url = \"\""));
    assert!(text.contains("model = \"\""));
    assert!(!text.contains("# api_key"));
    assert!(!text.contains("reasoning_effort"));
    assert!(!text.contains("max_tokens"));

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
    assert!(content.contains("api_key = \"\""));
    assert!(content.contains("base_url = \"\""));
    assert!(content.contains("model = \"\""));
    assert!(content.contains("shell = \"/bin/sh\""));
    assert!(content.contains("max_turns = 1024"));
    assert!(content.contains("max_tool_result_chars = 20000"));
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
fn save_context_defaults_true_and_parses_switch() {
    assert!(Config::defaults().runtime.save_context);
    let cfg = parse("[runtime]\nsave_context = false\n").unwrap();
    assert_eq!(cfg.runtime.save_context, Some(false));
    assert!(
        parse("[runtime]\nsave_context = nope\n")
            .unwrap_err()
            .contains("save_context")
    );
    assert!(init_template(Some("/bin/sh")).contains("save_context = true"));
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

#[test]
fn provider_templates_parse_and_contain_required_fields() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("templates")
        .join("providers");
    let mut count = 0;
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        count += 1;
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("# Docs: http"),
            "{}: missing official docs URL header",
            path.display()
        );
        let cfg = parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(cfg.provider.api_key, None, "{}", path.display());
        assert!(
            cfg.provider
                .base_url
                .as_deref()
                .is_some_and(|v| !v.is_empty()),
            "{}: missing base_url",
            path.display()
        );
        assert!(
            cfg.provider.model.as_deref().is_some_and(|v| !v.is_empty()),
            "{}: missing model",
            path.display()
        );
    }
    assert_eq!(count, 12, "expected 12 provider templates");
}

#[test]
fn higher_layer_empty_strings_do_not_clear_lower_values() {
    let dir = temp_dir("empty-inherit");
    let user = dir.join("user.toml");
    let project = dir.join("project.toml");
    fs::write(
        &user,
        "[provider]\nbase_url = \"https://user.example\"\nmodel = \"user-model\"\nendpoint = \"https://user.example/ep\"\n[runtime]\nshell = \"/bin/sh\"\n",
    )
    .unwrap();
    fs::write(
        &project,
        "[provider]\nbase_url = \"\"\nmodel = \"\"\nendpoint = \"\"\n[runtime]\nshell = \"\"\n",
    )
    .unwrap();
    let loaded = resolve_layered(Some(&project), Some(&user)).unwrap();
    let p = &loaded.config.provider;
    assert_eq!(p.base_url, "https://user.example");
    assert_eq!(p.model, "user-model");
    assert_eq!(p.endpoint.as_deref(), Some("https://user.example/ep"));
    assert_eq!(loaded.config.runtime.shell, Some(PathBuf::from("/bin/sh")));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn false_and_zero_are_real_overrides_across_layers() {
    let dir = temp_dir("bool-override");
    let user = dir.join("user.toml");
    let project = dir.join("project.toml");
    fs::write(
        &user,
        "[runtime]\nenable_tools = true\nmax_turns = 100\nobfuscate_api_key = true\n[output]\nthinking = true\nstream = true\nmetadata = true\n",
    )
    .unwrap();
    fs::write(
        &project,
        "[runtime]\nenable_tools = false\nmax_turns = 0\nmax_tool_result_chars = 500\nobfuscate_api_key = false\nsave_context = false\n[output]\nthinking = false\nstream = false\nmetadata = false\n",
    )
    .unwrap();
    let loaded = resolve_layered(Some(&project), Some(&user)).unwrap();
    let cfg = &loaded.config;
    assert!(!cfg.runtime.enable_tools);
    assert_eq!(cfg.runtime.max_turns, None, "0 overrides to unlimited");
    assert_eq!(cfg.runtime.max_tool_result_chars, 500);
    assert!(!cfg.runtime.obfuscate_api_key);
    assert!(!cfg.runtime.save_context, "false overrides default true");
    assert!(!cfg.output.thinking);
    assert!(!cfg.output.stream);
    assert!(!cfg.output.metadata);
    fs::remove_dir_all(dir).unwrap();
}
