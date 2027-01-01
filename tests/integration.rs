//! Gated end-to-end test against the real DeepSeek API.
//!
//! Run with `GISH_INTEGRATION=1 DEEPSEEK_API_KEY=... cargo test --test integration -- --nocapture`.
//! Skipped by default so CI does not consume API quota. The test harness injects
//! `DEEPSEEK_API_KEY` into a temporary `gish.toml`; gish itself only reads the
//! key from config files, never from the environment.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gish-integration-test-{}-{}",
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
fn full_shell_tool_loop() {
    if std::env::var("GISH_INTEGRATION").as_deref() != Ok("1") {
        eprintln!("skipping integration test; set GISH_INTEGRATION=1 to run");
        return;
    }
    let api_key = std::env::var("DEEPSEEK_API_KEY").unwrap_or_default();
    if api_key.is_empty() {
        eprintln!("skipping integration test; DEEPSEEK_API_KEY not set");
        return;
    }

    let dir = temp_dir();
    fs::write(dir.join("sample.rs"), "fn main() {}\n").unwrap();
    fs::write(
        dir.join("gish.toml"),
        format!(
            "[provider]\nbase_url = \"https://api.deepseek.com\"\nmodel = \"deepseek-flash\"\napi_key = \"{api_key}\"\n[runtime]\n[output]\n"
        ),
    )
    .unwrap();

    // `--init` with no explicit path creates gish.jsonl in cwd.
    let ctx = dir.join("gish.jsonl");
    let init = Command::new(env!("CARGO_BIN_EXE_gish"))
        .arg("--init")
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(init.status.code(), Some(0));
    assert!(ctx.is_file());

    let mut text = fs::read_to_string(&ctx).unwrap();
    text.push_str("{\"role\":\"user\",\"content\":\"列出当前目录的 .rs 文件\"}\n");
    fs::write(&ctx, text).unwrap();

    // No CLI context path: default gish.jsonl is read. Use JSON + metadata.
    let out = Command::new(env!("CARGO_BIN_EXE_gish"))
        .args([
            "--format",
            "json",
            "--metadata-output",
            "--tool-output",
            "all",
        ])
        .current_dir(&dir)
        .env_remove("DEEPSEEK_API_KEY")
        .env("XDG_CONFIG_HOME", dir.join("xdg-empty"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    assert!(!stdout.trim().is_empty(), "stdout was empty");

    let lines: Vec<serde_json::Value> = fs::read_to_string(&ctx)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let last = lines.last().unwrap();
    assert_eq!(last["role"], "assistant");
    assert!(
        last["content"]
            .as_str()
            .map(|c| !c.is_empty())
            .unwrap_or(false)
    );

    let has_tool = lines.iter().any(|m| m["role"] == "tool");
    eprintln!("tool round-trip observed: {has_tool}");
    eprintln!("jsonl lines: {}", lines.len());
    fs::remove_dir_all(dir).unwrap();
}
