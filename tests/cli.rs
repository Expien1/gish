//! CLI behavior tests that need no network access.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "gish-cli-test-{tag}-{}-{}-{n}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn gish(args: &[&str], cwd: &PathBuf) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gish"))
        .args(args)
        .current_dir(cwd)
        .env_remove("DEEPSEEK_API_KEY")
        .env("XDG_CONFIG_HOME", cwd.join("xdg-empty"))
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn version_prints_version() {
    let dir = temp_dir("version");
    let out = gish(&["--version"], &dir);
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).starts_with("gish "));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn init_creates_template_and_refuses_overwrite() {
    let dir = temp_dir("init");
    let ctx = dir.join("context.jsonl");
    let ctx_str = ctx.to_string_lossy().into_owned();

    let out = gish(&["--init", "--context-file", &ctx_str], &dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let text = fs::read_to_string(&ctx).unwrap();
    let first: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(first["role"], "system");
    assert!(first["content"].as_str().unwrap().contains("gish"));

    let out = gish(&["--init", "--context-file", &ctx_str], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("already exists"));
    assert_eq!(fs::read_to_string(&ctx).unwrap(), text);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_context_file_exits_2_with_hint() {
    let dir = temp_dir("missing");
    let out = gish(&["--context-file", "nope.jsonl"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("--init"));
    assert!(stdout(&out).is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_context_file_option_exits_2() {
    let dir = temp_dir("noopt");
    let out = gish(&["--verbose"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("--context-file"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_pending_input_exits_0_with_message() {
    let dir = temp_dir("noinput");
    let ctx = dir.join("context.jsonl");
    let ctx_str = ctx.to_string_lossy().into_owned();
    assert_eq!(
        gish(&["--init", "--context-file", &ctx_str], &dir)
            .status
            .code(),
        Some(0)
    );

    let out = gish(&["--context-file", &ctx_str], &dir);
    assert_eq!(out.status.code(), Some(0));
    assert!(stderr(&out).contains("no pending user input"));
    assert!(stdout(&out).is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn multiple_input_sources_rejected() {
    let dir = temp_dir("multi");
    let ctx = dir.join("context.jsonl");
    let ctx_str = ctx.to_string_lossy().into_owned();
    assert_eq!(
        gish(&["--init", "--context-file", &ctx_str], &dir)
            .status
            .code(),
        Some(0)
    );
    let input_file = dir.join("input.txt");
    fs::write(&input_file, "from file").unwrap();

    let out = gish(
        &[
            "--context-file",
            &ctx_str,
            "--input-file",
            input_file.to_str().unwrap(),
            "from argument",
        ],
        &dir,
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("multiple input sources"));
    // Context must be untouched.
    assert_eq!(fs::read_to_string(&ctx).unwrap().lines().count(), 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_api_key_exits_2_before_network_and_leaves_context_unchanged() {
    let dir = temp_dir("nokey");
    let ctx = dir.join("context.jsonl");
    let ctx_str = ctx.to_string_lossy().into_owned();
    assert_eq!(
        gish(&["--init", "--context-file", &ctx_str], &dir)
            .status
            .code(),
        Some(0)
    );
    let before = fs::read_to_string(&ctx).unwrap();

    let out = gish(&["--context-file", &ctx_str, "hello"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(stderr(&out).trim(), "gish: DEEPSEEK_API_KEY not set");
    assert!(stdout(&out).is_empty());
    assert_eq!(fs::read_to_string(&ctx).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_config_exits_2() {
    let dir = temp_dir("badcfg");
    let ctx = dir.join("context.jsonl");
    let ctx_str = ctx.to_string_lossy().into_owned();
    assert_eq!(
        gish(&["--init", "--context-file", &ctx_str], &dir)
            .status
            .code(),
        Some(0)
    );
    fs::write(dir.join(".gish.toml"), "unknown_key = \"x\"\n").unwrap();

    let out = gish(&["--context-file", &ctx_str, "hello"], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("invalid configuration"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pending_user_without_key_exits_2() {
    let dir = temp_dir("pending");
    let ctx = dir.join("context.jsonl");
    let ctx_str = ctx.to_string_lossy().into_owned();
    assert_eq!(
        gish(&["--init", "--context-file", &ctx_str], &dir)
            .status
            .code(),
        Some(0)
    );
    let mut text = fs::read_to_string(&ctx).unwrap();
    text.push_str("{\"role\":\"user\",\"content\":\"hi\"}\n");
    fs::write(&ctx, text).unwrap();

    let out = gish(&["--context-file", &ctx_str], &dir);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("DEEPSEEK_API_KEY not set"));
    fs::remove_dir_all(dir).unwrap();
}
