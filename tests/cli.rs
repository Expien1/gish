//! CLI behavior tests that need no network access.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use common::{run_gish, stderr, stdout, temp_dir as common_temp_dir};

fn temp_dir(tag: &str) -> PathBuf {
    common_temp_dir(&format!("cli-{tag}"))
}

fn gish(args: &[&str], cwd: &Path) -> Output {
    run_gish(cwd, args)
}

#[test]
fn version_prints_version_with_long_and_short_flags() {
    let dir = temp_dir("version");
    for flag in ["--version", "-v"] {
        let out = gish(&[flag], &dir);
        assert_eq!(out.status.code(), Some(0));
        assert!(stdout(&out).starts_with("gish "));
    }
    // Run-only save flags are ignored by --version.
    let out = gish(&["--version", "--no-save"], &dir);
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).starts_with("gish "));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn help_via_h_and_long_flag() {
    let dir = temp_dir("help");
    for flag in ["-h", "--help"] {
        let out = gish(&[flag], &dir);
        assert_eq!(out.status.code(), Some(0));
        let text = stdout(&out);
        assert!(text.contains("Usage:"), "{text}");
        assert!(text.contains("-c, --context <PATH>"), "{text}");
        assert!(text.contains("-f, --config"), "{text}");
        assert!(text.contains("--format <FMT>"), "{text}");
        assert!(
            text.contains("Output format: text (default), json, jsonl"),
            "{text}"
        );
        assert!(text.contains("-v, --version"), "{text}");
        assert!(text.contains("--tool-output"), "{text}");
        assert!(text.contains("--[no-]thinking-output"), "{text}");
        assert!(text.contains("--[no-]metadata-output"), "{text}");
        assert!(text.contains("--tools / -nt, --no-tools"), "{text}");
        assert!(text.contains("-s, --stream / --no-stream"), "{text}");
        assert!(!text.contains("-j, --json"), "{text}");
        assert!(!text.contains("--show-"), "{text}");
        assert!(text.contains("-nt, --no-tools"), "{text}");
        assert!(text.contains("--[no-]save"), "{text}");
        assert!(text.contains("--obfuscate-key"), "{text}");
        assert!(text.contains("--color"), "{text}");
        assert!(text.contains("--print-request"), "{text}");
        assert!(!text.contains("-t, --tool-output"), "{text}");
        assert!(!text.contains("Input:"), "{text}");
        assert!(!text.contains("Files:"), "{text}");
        assert!(!text.contains("Tools:"), "{text}");
        assert!(!text.contains("-T, --thinking-output"), "{text}");
        assert!(!text.contains("-m, --metadata-output"), "{text}");
        assert!(!text.contains("Examples:"), "{text}");
        assert!(text.contains("Unix-philosophy agent harness"), "{text}");
        assert!(text.contains("Conversation:"), "{text}");
        assert!(text.contains("Setup:"), "{text}");
        assert!(text.contains("Output:"), "{text}");
        assert!(text.contains("Preview:"), "{text}");
        assert!(text.contains("--tool-output <MODE>"), "{text}");
        assert!(text.contains("-s, --stream"), "{text}");
        assert!(text.contains("-nt, --no-tools"), "{text}");
        assert!(text.contains("Info:"), "{text}");
        // Compact layout: every line fits 80 columns (no COLUMNS override).
        for line in text.lines() {
            assert!(line.chars().count() <= 80, "line too long: {line:?}");
        }
        // Unix-style columns: the longest spec is followed by exactly two
        // spaces and every description starts at the same column.
        assert!(
            text.contains("-s, --stream / --no-stream  Stream plain-text output"),
            "{text}"
        );
        let desc_col = |spec: &str| -> usize {
            let line = text
                .lines()
                .find(|line| line.trim_start().starts_with(spec))
                .unwrap_or_else(|| panic!("missing spec {spec}"));
            let end = line.find(spec).unwrap() + spec.chars().count();
            end + line[end..].chars().take_while(|c| *c == ' ').count()
        };
        let col = desc_col("-s, --stream / --no-stream");
        assert_eq!(desc_col("--[no-]save"), col, "{text}");
        assert_eq!(desc_col("--format <FMT>"), col, "{text}");
        assert_eq!(desc_col("-h, --help"), col, "{text}");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn help_wraps_to_columns_env() {
    let dir = temp_dir("help-columns");
    let out = Command::new(env!("CARGO_BIN_EXE_gish"))
        .arg("--help")
        .current_dir(&dir)
        .env("COLUMNS", "60")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("--[no-]thinking-output"), "{text}");
    assert!(text.contains("Conversation:"), "{text}");
    for line in text.lines() {
        assert!(
            line.chars().count() <= 60,
            "line exceeds COLUMNS=60: {line:?}"
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn init_defaults_to_gish_jsonl_and_refuses_overwrite() {
    let dir = temp_dir("init-default");
    let out = gish(&["--init"], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let init_err = stderr(&out);
    assert!(init_err.contains("created gish.jsonl"), "{init_err}");
    assert!(init_err.contains("created gish.toml"), "{init_err}");
    assert!(init_err.contains("api_key"), "{init_err}");
    assert!(init_err.contains("next: gish \"your task\""), "{init_err}");
    assert!(init_err.contains("gish --help"), "{init_err}");
    assert!(!init_err.contains("Usage:"), "{init_err}");
    assert!(stdout(&out).is_empty());
    let ctx = dir.join("gish.jsonl");
    let text = fs::read_to_string(&ctx).unwrap();
    let first: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(first["role"], "system");
    assert!(first["content"].as_str().unwrap().contains("gish"));
    let cfg_path = dir.join("gish.toml");
    let cfg_text = fs::read_to_string(&cfg_path).unwrap();
    assert!(cfg_text.contains("[provider]"));
    assert!(cfg_text.contains("[runtime]"));
    assert!(cfg_text.contains("[output]"));
    assert!(!cfg_text.contains("[gish]"));
    // gish's own runtime/output defaults are active; [provider] has only active empty required fields.
    assert!(cfg_text.contains("max_turns = 1024"));
    assert!(cfg_text.contains("max_tool_result_chars = 20000"));
    assert!(cfg_text.contains("format = \"text\""));
    assert!(cfg_text.contains("metadata = false"));
    assert!(cfg_text.contains("tools = \"off\""));
    assert!(cfg_text.contains("thinking = false"));
    assert!(cfg_text.contains("api_key = \"\""));
    assert!(cfg_text.contains("base_url = \"\""));
    assert!(cfg_text.contains("model = \"\""));
    assert!(!cfg_text.contains("# api_key"));
    assert!(!cfg_text.contains("reasoning_effort"));
    assert!(!cfg_text.contains("max_tokens"));
    // The template embeds the auto-detected absolute shell path.
    assert!(cfg_text.contains("shell = \""), "{cfg_text}");
    assert!(!cfg_text.contains("shell = \"\""), "{cfg_text}");

    let out = gish(&["-i"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("already exists"));
    assert_eq!(fs::read_to_string(&ctx).unwrap(), text);
    assert_eq!(fs::read_to_string(&cfg_path).unwrap(), cfg_text);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn disabled_repair_reports_errors_without_modifying_context() {
    let dir = temp_dir("repair-off");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    let ctx = dir.join("gish.jsonl");

    // invalid_lines = false: malformed trailing line is an error, file untouched.
    let original = format!("{}{{broken\n", fs::read_to_string(&ctx).unwrap());
    fs::write(&ctx, &original).unwrap();
    fs::write(dir.join("gish.toml"), "[repair]\ninvalid_lines = false\n").unwrap();
    let out = gish(&[], &dir);
    assert_eq!(out.status.code(), Some(1), "stderr: {}", stderr(&out));
    let err = stderr(&out);
    assert!(err.contains("repair.invalid_lines is false"), "{err}");
    assert_eq!(fs::read_to_string(&ctx).unwrap(), original);

    // tool_pairing = false: orphan tool message is an error, file untouched.
    let orphan = format!(
        "{}\n{}\n",
        fs::read_to_string(&ctx).unwrap().lines().next().unwrap(),
        "{\"role\":\"tool\",\"tool_call_id\":\"call_x\",\"content\":\"out\"}"
    );
    fs::write(&ctx, format!("{orphan}\n")).unwrap();
    fs::write(dir.join("gish.toml"), "[repair]\ntool_pairing = false\n").unwrap();
    let out = gish(&[], &dir);
    assert_eq!(out.status.code(), Some(1), "stderr: {}", stderr(&out));
    let err = stderr(&out);
    assert!(err.contains("repair.tool_pairing is false"), "{err}");
    assert!(err.contains("line 2"), "{err}");
    assert_eq!(fs::read_to_string(&ctx).unwrap(), format!("{orphan}\n"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn init_keeps_existing_config_and_supports_custom_config_path() {
    let dir = temp_dir("init-cfg");
    fs::write(dir.join("gish.toml"), "[provider]\nmodel = \"custom\"\n").unwrap();
    let out = gish(&["--init"], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let err_text = stderr(&out);
    assert!(err_text.contains("gish.toml already exists; left unchanged"));
    assert!(err_text.contains("next: ensure [provider] api_key is set in gish.toml"));
    assert!(err_text.contains("gish --help"));
    assert!(!err_text.contains("Usage:"));
    assert_eq!(
        fs::read_to_string(dir.join("gish.toml")).unwrap(),
        "[provider]\nmodel = \"custom\"\n"
    );
    assert!(dir.join("gish.jsonl").is_file());

    // Existing config is a non-fatal warning (yellow, exit 0).
    let dir_warn = temp_dir("init-cfg-warn");
    fs::write(dir_warn.join("gish.toml"), "[provider]\n").unwrap();
    let out = gish(&["--init", "--color", "always"], &dir_warn);
    assert_eq!(out.status.code(), Some(0));
    let err_warn = stderr(&out);
    assert!(err_warn.contains("\x1b[33m"), "{err_warn:?}");
    assert!(
        err_warn.contains("already exists; left unchanged"),
        "{err_warn}"
    );
    fs::remove_dir_all(dir_warn).unwrap();

    let dir2 = temp_dir("init-cfg-custom");
    let out = gish(&["--init", "-f", "my.toml"], &dir2);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert!(dir2.join("my.toml").is_file());
    assert!(!dir2.join("gish.toml").exists());
    fs::remove_dir_all(dir).unwrap();
    fs::remove_dir_all(dir2).unwrap();
}

fn gish_with_stdin(args: &[&str], cwd: &PathBuf, input: &str) -> Output {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_gish"))
        .args(args)
        .current_dir(cwd)
        .env_remove("DEEPSEEK_API_KEY")
        .env("XDG_CONFIG_HOME", cwd.join("xdg-empty"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn init_system_prompt(dir: &Path) -> serde_json::Value {
    let text = fs::read_to_string(dir.join("gish.jsonl")).unwrap();
    assert_eq!(text.lines().count(), 1);
    serde_json::from_str(text.lines().next().unwrap()).unwrap()
}

#[test]
fn init_accepts_file_positional_text_and_stdin_prompts() {
    // Existing file path reads its contents (BOM stripped).
    let dir = temp_dir("init-prompt-file");
    fs::write(
        dir.join("prompt.txt"),
        "\u{feff}You are a terse reviewer.\n",
    )
    .unwrap();
    let out = gish(&["--init", "prompt.txt"], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let first = init_system_prompt(&dir);
    assert_eq!(first["role"], "system");
    assert_eq!(first["content"], "You are a terse reviewer.\n");
    fs::remove_dir_all(dir).unwrap();

    // Non-path positional arguments are literal text, joined with spaces.
    let dir = temp_dir("init-prompt-text");
    let out = gish(&["--init", "You", "are", "literal."], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert_eq!(init_system_prompt(&dir)["content"], "You are literal.");
    fs::remove_dir_all(dir).unwrap();

    // Missing path is literal text as well (same rule as --input).
    let dir = temp_dir("init-prompt-literal-path");
    let out = gish(&["--init", "missing.txt"], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert_eq!(init_system_prompt(&dir)["content"], "missing.txt");
    fs::remove_dir_all(dir).unwrap();

    // Piped stdin becomes the system prompt.
    let dir = temp_dir("init-prompt-stdin");
    let out = gish_with_stdin(&["--init"], &dir, "From stdin\n");
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert_eq!(init_system_prompt(&dir)["content"], "From stdin\n");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn init_rejects_multiple_prompt_sources() {
    let dir = temp_dir("init-prompt-multi");
    let out = gish_with_stdin(&["--init", "positional"], &dir, "stdin");
    assert_eq!(out.status.code(), Some(2));
    let err = stderr(&out);
    assert!(err.contains("multiple system prompt sources"), "{err}");
    assert!(!dir.join("gish.jsonl").exists());
    assert!(!dir.join("gish.toml").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn init_rejects_run_only_options() {
    let dir = temp_dir("init-conflicts");
    let cases: &[(&[&str], &str)] = &[
        (&["--init", "--input", "x"], "--input"),
        (&["--init", "--tool-output", "all"], "--tool-output"),
        (&["--init", "--thinking-output"], "--thinking-output"),
        (&["--init", "--metadata-output"], "--metadata-output"),
        (&["--init", "--no-tools"], "--no-tools"),
        (&["--init", "--no-save"], "--no-save"),
        (&["--init", "--save"], "--save"),
        (&["--init", "--version"], "--version"),
        (&["--init", "--obfuscate-key"], "--obfuscate-key"),
    ];
    for (args, option) in cases {
        let out = gish(args, &dir);
        assert_eq!(out.status.code(), Some(2), "args: {args:?}");
        let err = stderr(&out);
        assert!(
            err.contains(&format!("{option} cannot be combined with --init")),
            "args: {args:?}, stderr: {err}"
        );
        assert!(!dir.join("gish.jsonl").exists(), "args: {args:?}");
        assert!(!dir.join("gish.toml").exists(), "args: {args:?}");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn init_with_custom_context_path() {
    let dir = temp_dir("init-custom");
    let out = gish(&["-i", "-c", "custom.jsonl"], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert!(dir.join("custom.jsonl").is_file());
    assert!(dir.join("gish.toml").is_file());
    assert!(!dir.join("gish.jsonl").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn obfuscate_key_rewrites_plaintext_and_is_idempotent() {
    let dir = temp_dir("obfkey");
    let cfg = dir.join("gish.toml");
    fs::write(
        &cfg,
        "# keep\n[provider]\napi_key = \"sk-test\"  # mine\nmodel = \"m\"\n[runtime]\nobfuscate_api_key = false\n",
    )
    .unwrap();
    let out = gish(&["--obfuscate-key"], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert!(
        stderr(&out).contains("obfuscated api_key in"),
        "{}",
        stderr(&out)
    );
    assert!(stdout(&out).is_empty());
    assert!(!dir.join("gish.jsonl").exists());
    let text = fs::read_to_string(&cfg).unwrap();
    assert!(text.contains("# keep"), "{text}");
    assert!(text.contains("model = \"m\""), "{text}");
    assert!(text.contains("obfuscate_api_key = false"), "{text}");
    let key_line = text
        .lines()
        .find(|l| l.trim_start().starts_with("api_key = \""))
        .unwrap();
    assert!(key_line.contains("gish-enc:"), "{key_line}");
    assert!(!key_line.contains("sk-test"), "{key_line}");
    assert!(key_line.contains("# mine"), "{key_line}");

    // Second run validates and leaves the file unchanged.
    let out = gish(&["--obfuscate-key"], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert!(
        stderr(&out).contains("already obfuscated; unchanged"),
        "{}",
        stderr(&out)
    );
    assert_eq!(fs::read_to_string(&cfg).unwrap(), text);

    // Custom config path via -f.
    let dir2 = temp_dir("obfkey-f");
    let custom = dir2.join("my.toml");
    fs::write(&custom, "[provider]\napi_key = \"sk-other\"\n").unwrap();
    let out = gish(&["--obfuscate-key", "-f", "my.toml"], &dir2);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let text2 = fs::read_to_string(&custom).unwrap();
    assert!(text2.contains("gish-enc:"), "{text2}");
    assert!(!text2.contains("sk-other"), "{text2}");
    fs::remove_dir_all(dir).unwrap();
    fs::remove_dir_all(dir2).unwrap();
}

#[test]
fn obfuscate_key_errors_and_conflicts() {
    let dir = temp_dir("obfkey-err");
    // Missing key.
    fs::write(dir.join("gish.toml"), "[provider]\nmodel = \"m\"\n").unwrap();
    let out = gish(&["--obfuscate-key"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("api_key not set in config"),
        "{}",
        stderr(&out)
    );

    // Conflicts with run/help options and positional input.
    let cases: &[(&[&str], &str)] = &[
        (&["--obfuscate-key", "--version"], "--version"),
        (&["--obfuscate-key", "--input", "x"], "--input"),
        (
            &["--obfuscate-key", "--tool-output", "all"],
            "--tool-output",
        ),
        (
            &["--obfuscate-key", "--thinking-output"],
            "--thinking-output",
        ),
        (
            &["--obfuscate-key", "--metadata-output"],
            "--metadata-output",
        ),
        (&["--obfuscate-key", "--no-tools"], "--no-tools"),
        (&["--obfuscate-key", "--no-save"], "--no-save"),
        (&["--obfuscate-key", "hello"], "MESSAGE"),
    ];
    for (args, option) in cases {
        let out = gish(args, &dir);
        assert_eq!(out.status.code(), Some(2), "args: {args:?}");
        let err = stderr(&out);
        assert!(
            err.contains(&format!("{option} cannot be combined with --obfuscate-key")),
            "args: {args:?}, stderr: {err}"
        );
    }
    let out = gish(&["--obfuscate-key", "--format", "json"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("cannot be combined with --format"),
        "{}",
        stderr(&out)
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_context_file_exits_2_with_hint() {
    let dir = temp_dir("missing-default");
    let out = gish(&[], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("gish.jsonl"));
    assert!(stderr(&out).contains("--init"));

    let out = gish(&["--context", "nope.jsonl"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("--init"));
    assert!(stdout(&out).is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_pending_input_exits_0_with_message_without_requiring_config() {
    let dir = temp_dir("noinput");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));

    let out = gish(&[], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert!(stderr(&out).contains("no pending user input"));
    assert!(stdout(&out).is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn color_option_applies_to_parse_errors_and_status_messages() {
    let dir = temp_dir("color-semantics");
    // `--color` is honored even when argument parsing itself fails.
    let out = gish(&["--color", "always", "--definitely-invalid"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("\x1b[1;31m"), "{:?}", stderr(&out));
    let out = gish(&["--color=never", "--definitely-invalid"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(!stderr(&out).contains("\x1b["), "{:?}", stderr(&out));

    // Status message for no pending input uses the default color (no ANSI even with always).
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    let out = gish(&["--color", "always"], &dir);
    assert_eq!(out.status.code(), Some(0));
    let err = stderr(&out);
    assert!(err.contains("no pending user input"), "{err}");
    assert!(!err.contains("\x1b["), "{err:?}");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn multiple_input_sources_rejected() {
    let dir = temp_dir("multi");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    let before = fs::read_to_string(dir.join("gish.jsonl")).unwrap();

    let out = gish(&["--input", "from option", "from argument"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("multiple input sources"));
    assert_eq!(fs::read_to_string(dir.join("gish.jsonl")).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_api_key_in_config_exits_2_before_network_and_leaves_context_unchanged() {
    let dir = temp_dir("nokey");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    fs::write(
        dir.join("gish.toml"),
        "[provider]\nmodel = \"deepseek-flash\"\n",
    )
    .unwrap();
    let before = fs::read_to_string(dir.join("gish.jsonl")).unwrap();

    let out = gish(&["hello"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(stderr(&out).trim(), "gish: api_key not set in config");
    assert!(stdout(&out).is_empty());
    assert_eq!(fs::read_to_string(dir.join("gish.jsonl")).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn malformed_obfuscated_api_key_exits_2_without_network() {
    let dir = temp_dir("badobf");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    fs::write(
        dir.join("gish.toml"),
        "[provider]\napi_key = \"gish-enc:123:!!!\"\n",
    )
    .unwrap();
    let before = fs::read_to_string(dir.join("gish.jsonl")).unwrap();

    let out = gish(&["hello"], &dir);
    assert_eq!(out.status.code(), Some(2));
    let err = stderr(&out);
    assert!(err.contains("malformed obfuscated api_key"), "{err}");
    assert!(stdout(&out).is_empty());
    assert_eq!(fs::read_to_string(dir.join("gish.jsonl")).unwrap(), before);
    assert!(
        fs::read_to_string(dir.join("gish.toml"))
            .unwrap()
            .contains("gish-enc:123:!!!")
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn environment_api_key_is_ignored() {
    let dir = temp_dir("envignored");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    let out = Command::new(env!("CARGO_BIN_EXE_gish"))
        .args(["--context", "gish.jsonl", "hello"])
        .current_dir(&dir)
        .env("DEEPSEEK_API_KEY", "sk-env-should-be-ignored")
        .env("XDG_CONFIG_HOME", dir.join("xdg-empty"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("api_key not set in config"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_config_exits_2() {
    let dir = temp_dir("badcfg");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    fs::write(dir.join("gish.toml"), "[runtime]\nunknown_key = 1\n").unwrap();

    let out = gish(&["hello"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("invalid configuration"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn explicit_config_replaces_default_config_lookup() {
    let dir = temp_dir("explicitcfg");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    // Broken project gish.toml must be ignored when --config is given.
    fs::write(dir.join("gish.toml"), "[runtime]\nbroken = 1\n").unwrap();
    fs::write(
        dir.join("other.toml"),
        "[provider]\nmodel = \"deepseek-flash\"\n",
    )
    .unwrap();

    let out = gish(&["-f", "other.toml", "hello"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("api_key not set in config"),
        "{}",
        stderr(&out)
    );
    assert!(!stderr(&out).contains("invalid configuration"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_explicit_config_exits_2() {
    let dir = temp_dir("missingcfg");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    let out = gish(&["-f", "nope.toml", "hello"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("config file not found"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pending_user_without_key_exits_2() {
    let dir = temp_dir("pending");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    let ctx = dir.join("gish.jsonl");
    let mut text = fs::read_to_string(&ctx).unwrap();
    text.push_str("{\"role\":\"user\",\"content\":\"hi\"}\n");
    fs::write(&ctx, text).unwrap();

    let out = gish(&[], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("api_key not set in config"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn broken_tool_pairing_is_repaired_on_load() {
    let dir = temp_dir("repair");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    let ctx = dir.join("gish.jsonl");
    let mut text = fs::read_to_string(&ctx).unwrap();
    text.push_str(
        "{\"role\":\"assistant\",\"content\":null,\"reasoning_content\":\"r\",\"tool_calls\":[{\"id\":\"call_x\",\"type\":\"function\",\"function\":{\"name\":\"shell\",\"arguments\":\"{\\\"command\\\":\\\"ls\\\"}\"}}]}\n",
    );
    text.push_str("{\"role\":\"user\",\"content\":\"hi\"}\n");
    fs::write(&ctx, text).unwrap();

    // No API key: repair still happens during context load, before the key check.
    let out = gish(&[], &dir);
    assert_eq!(out.status.code(), Some(2));
    let stderr_text = stderr(&out);
    assert!(
        stderr_text.contains("dropped tool_call `call_x`"),
        "{stderr_text}"
    );
    assert!(
        stderr_text.contains("api_key not set in config"),
        "{stderr_text}"
    );

    let lines: Vec<serde_json::Value> = fs::read_to_string(&ctx)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["role"], "system");
    assert_eq!(lines[1]["role"], "user");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn json_mode_errors_no_pending_and_conflicts() {
    let dir = temp_dir("json-cli");
    // --format with --version is rejected; errors stay on stderr, stdout is empty.
    let out = gish(&["--format", "json", "--version"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout(&out).is_empty());
    assert!(stderr(&out).contains("cannot be combined with --format"));

    // No pending input with JSON format emits {"messages":[]} (no usage without metadata).
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    let out = gish(&["--format", "json"], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let obj = report.as_object().unwrap();
    assert_eq!(obj.len(), 1);
    assert_eq!(report["messages"].as_array().unwrap().len(), 0);

    // Missing api_key: stderr only, stdout stays empty, exit 2.
    let out = gish(&["--format", "json", "hello"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout(&out).is_empty());
    assert!(stderr(&out).contains("api_key not set in config"));

    // --metadata-output without JSON format is a usage error.
    let out = gish(&["--metadata-output"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout(&out).is_empty());
    assert!(stderr(&out).contains("--metadata-output requires JSON output"));

    // Invalid --tool-output value is rejected by CLI parsing with a concise hint (no full help).
    let out = gish(&["--tool-output", "call"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout(&out).is_empty());
    let err = stderr(&out);
    assert!(err.contains("invalid tools mode"), "{err}");
    assert!(err.contains("Try 'gish --help' for usage."), "{err}");
    assert!(!err.contains("Usage:"), "{err}");

    // Output flags parse correctly together (no pending input => exit 0).
    let out = gish(
        &[
            "--format",
            "json",
            "--tool-output",
            "call_only",
            "--thinking-output",
            "--metadata-output",
        ],
        &dir,
    );
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn jsonl_mode_errors_no_pending_and_conflicts() {
    let dir = temp_dir("jsonl-cli");
    for args in [
        vec!["--format", "jsonl", "--version"],
        vec!["--format", "jsonl", "--init"],
        vec!["--format", "jsonl", "--obfuscate-key"],
        vec!["--format", "jsonl", "--print-request"],
        vec!["--format", "jsonl", "--dry-run"],
    ] {
        let out = gish(&args, &dir);
        assert_eq!(out.status.code(), Some(2), "args: {args:?}");
        assert!(stdout(&out).is_empty(), "args: {args:?}");
        assert!(
            stderr(&out).contains("cannot be combined") && stderr(&out).contains("--format"),
            "args: {args:?}, stderr: {}",
            stderr(&out)
        );
    }

    // No pending input: JSONL prints nothing at all (no wrapper), exit 0.
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    let out = gish(&["--format", "jsonl"], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    assert!(stdout(&out).is_empty(), "stdout: {}", stdout(&out));

    // --metadata-output requires plain JSON, not JSONL.
    let out = gish(&["--format", "jsonl", "--metadata-output"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout(&out).is_empty());
    assert!(stderr(&out).contains("--metadata-output requires JSON output"));

    // Streaming requires plain text.
    let out = gish(&["--format", "jsonl", "--stream"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout(&out).is_empty());
    assert!(stderr(&out).contains("cannot be combined with JSON output"));

    // Config metadata=true + format="jsonl" is also rejected.
    fs::write(
        dir.join("gish.toml"),
        "[output]\nformat = \"jsonl\"\nmetadata = true\n",
    )
    .unwrap();
    let out = gish(&[], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("--metadata-output requires JSON output"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn config_output_format_and_metadata_validation() {
    let dir = temp_dir("outcfg");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));
    fs::write(
        dir.join("gish.toml"),
        "[output]\nformat = \"json\"\nmetadata = true\n",
    )
    .unwrap();
    let out = gish(&[], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["messages"].as_array().unwrap().len(), 0);
    assert!(report["usage"].is_null());

    // metadata=true with text format is rejected before running.
    fs::write(
        dir.join("gish.toml"),
        "[output]\nformat = \"text\"\nmetadata = true\n",
    )
    .unwrap();
    let out = gish(&[], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("--metadata-output requires JSON output"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn color_always_colors_stderr_errors() {
    let dir = temp_dir("color-err");
    let out = gish(&["--color", "always", "-c", "missing.jsonl"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout(&out).is_empty());
    assert!(stderr(&out).contains("\x1b[1;31m"), "{}", stderr(&out));

    // Invalid color value rejected by CLI parsing.
    let out = gish(&["--color", "sometimes"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("invalid color mode"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_or_empty_base_url_and_model_exit_2() {
    let dir = temp_dir("missing-target");
    assert_eq!(gish(&["--init"], &dir).status.code(), Some(0));

    // api_key set, base_url missing -> error before any request/append.
    fs::write(
        dir.join("gish.toml"),
        "[provider]\napi_key = \"sk-test\"\nmodel = \"m\"\n",
    )
    .unwrap();
    let before = fs::read_to_string(dir.join("gish.jsonl")).unwrap();
    let out = gish(&["hello"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("base_url not set in config"),
        "{}",
        stderr(&out)
    );
    assert_eq!(fs::read_to_string(dir.join("gish.jsonl")).unwrap(), before);

    // base_url set, model missing -> error.
    fs::write(
        dir.join("gish.toml"),
        "[provider]\napi_key = \"sk-test\"\nbase_url = \"https://example.test\"\n",
    )
    .unwrap();
    let out = gish(&["hello"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("model not set in config"),
        "{}",
        stderr(&out)
    );

    // Empty strings behave like missing (e.g. `--init` template before filling).
    fs::write(
        dir.join("gish.toml"),
        "[provider]\napi_key = \"sk-test\"\nbase_url = \"\"\nmodel = \"\"\n",
    )
    .unwrap();
    let out = gish(&["hello"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("base_url not set in config"),
        "{}",
        stderr(&out)
    );

    // --print-request reports the same missing-field errors without side effects.
    let out = gish(&["--print-request"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("base_url not set in config"),
        "{}",
        stderr(&out)
    );
    assert!(stdout(&out).is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dry_run_conflicts_and_multiple_input_sources() {
    let dir = temp_dir("dryrunconflict");
    fs::write(
        dir.join("gish.jsonl"),
        "{\"role\":\"system\",\"content\":\"s\"}\n",
    )
    .unwrap();
    for args in [
        vec!["--dry-run", "--format", "json"],
        vec!["--dry-run", "--init"],
        vec!["--dry-run", "--version"],
        vec!["--dry-run", "--obfuscate-key"],
        vec!["--dry-run", "--print-request"],
        vec!["--dry-run", "--thinking-output"],
        vec!["--dry-run", "--metadata-output"],
        vec!["--dry-run", "--tool-output", "all"],
    ] {
        let out = gish(&args, &dir);
        assert_eq!(out.status.code(), Some(2), "args: {args:?}");
        let stderr = stderr(&out);
        assert!(
            stderr.contains("cannot be combined") && stderr.contains("--dry-run"),
            "args: {args:?}, stderr: {stderr}"
        );
        assert!(stderr.contains("Try 'gish --help' for usage."), "{stderr}");
        assert!(!stderr.contains("Usage:"), "{stderr}");
    }

    // --dry-run accepts --input AND positional input, so multiple sources are a usage error.
    let out = gish(&["--dry-run", "--input", "a", "b"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("multiple input sources"),
        "{}",
        stderr(&out)
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn contradictory_flag_pairs_are_usage_errors() {
    let dir = temp_dir("pairconflict");
    fs::write(
        dir.join("gish.jsonl"),
        "{\"role\":\"system\",\"content\":\"s\"}\n",
    )
    .unwrap();
    for (args, expected) in [
        (
            vec!["--stream", "--no-stream"],
            "--stream cannot be combined with --no-stream",
        ),
        (
            vec!["--thinking-output", "--no-thinking-output"],
            "--thinking-output cannot be combined with --no-thinking-output",
        ),
        (
            vec!["--metadata-output", "--no-metadata-output"],
            "--metadata-output cannot be combined with --no-metadata-output",
        ),
        (
            vec!["--tools", "--no-tools"],
            "--tools cannot be combined with --no-tools",
        ),
        (
            vec!["--save", "--no-save"],
            "--save cannot be combined with --no-save",
        ),
    ] {
        let out = gish(&args, &dir);
        assert_eq!(out.status.code(), Some(2), "args: {args:?}");
        let stderr = stderr(&out);
        assert!(
            stderr.contains(expected),
            "args: {args:?}, stderr: {stderr}"
        );
        assert!(stderr.contains("Try 'gish --help' for usage."), "{stderr}");
        assert!(stdout(&out).is_empty());
    }
    fs::remove_dir_all(dir).unwrap();
}
