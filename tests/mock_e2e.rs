//! End-to-end loop tests against a local mock Chat Completions server (no network, no API quota).

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use common::{
    MockServer, Reply, chat_response, load_messages, run_gish, temp_dir, text_message, tool_call,
};

fn setup(server: &MockServer, scenario: &str, extra: &str) -> (PathBuf, PathBuf) {
    let dir = temp_dir(scenario);
    let ctx = dir.join("context.jsonl");
    assert_eq!(
        run_gish(&dir, &["--init", "-c", ctx.to_str().unwrap()])
            .status
            .code(),
        Some(0)
    );
    fs::write(
        dir.join("gish.toml"),
        format!(
            "[provider]\nbase_url = \"{}/{scenario}\"\nmodel = \"mock-model\"\napi_key = \"mock-key\"\n{extra}",
            server.base_url
        ),
    )
    .unwrap();
    (dir, ctx)
}

fn chat_response_no_usage(message: Value) -> Reply {
    (200, json!({"choices": [{"message": message}]}).to_string())
}

#[test]
fn text_default_output_is_only_final_answer() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("t1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            chat_response(text_message("final-answer"), None)
        }
    });
    let (dir, ctx) = setup(&server, "textdefault", "");
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "final-answer\n");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.is_empty(),
        "default text mode should not emit extra diagnostics: {stderr}"
    );
    let msgs = load_messages(&ctx);
    assert_eq!(msgs.len(), 5); // system + user + assistant(tool) + tool + assistant
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn text_show_tools_and_thinking_is_clean_and_ordered() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("t1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            chat_response(text_message("done"), None)
        }
    });
    let (dir, ctx) = setup(&server, "textshow", "");
    // Options after the message are parsed as options, not message text.
    let out = run_gish(
        &dir,
        &[
            "-c",
            ctx.to_str().unwrap(),
            "go",
            "--tool-output",
            "all",
            "--thinking-output",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let pos = |needle: &str| {
        stdout
            .find(needle)
            .unwrap_or_else(|| panic!("missing {needle:?} in stdout: {stdout}"))
    };
    // order: reasoning -> command -> model-visible result -> final reasoning -> final answer
    assert!(pos("think-1") < pos("echo hi"));
    assert!(pos("echo hi") < pos("[exit: 0,"));
    assert!(pos("[exit: 0,") < pos("final thought"));
    assert!(pos("final thought") < pos("done"));
    assert!(stdout.ends_with("done\n"));
    assert!(!stdout.contains("gish>"));
    assert!(!stdout.contains("gish<"));
    assert!(!stdout.contains("timeout="));
    fs::remove_dir_all(dir).unwrap();

    // call_only: only command + final answer; no result or reasoning.
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("t1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            chat_response(text_message("done"), None)
        }
    });
    let (dir, ctx) = setup(&server, "textcallonly", "");
    let out = run_gish(
        &dir,
        &[
            "-c",
            ctx.to_str().unwrap(),
            "--tool-output",
            "call_only",
            "go",
        ],
    );
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("echo hi"));
    assert!(stdout.contains("done"));
    assert!(!stdout.contains("[exit: 0,"));
    assert!(!stdout.contains("think-1"));
    assert!(!stdout.contains("final thought"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn config_driven_output_options_apply() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("t1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            chat_response(text_message("done"), None)
        }
    });
    let (dir, ctx) = setup(
        &server,
        "cfgout",
        "[output]\ntools = \"all\"\nthinking = true\n",
    );
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("think-1") && stdout.contains("echo hi") && stdout.contains("[exit: 0,")
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn json_default_messages_final_only_and_no_metadata() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("j1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            chat_response(text_message("json-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "jsondefault", "");
    let out = run_gish(
        &dir,
        &["--format", "json", "-c", ctx.to_str().unwrap(), "go"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let obj = report.as_object().unwrap();
    assert_eq!(obj.len(), 1, "keys: {:?}", obj.keys().collect::<Vec<_>>());
    let messages = report["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "assistant");
    assert_eq!(messages[0]["content"], "json-final");
    assert!(messages[0].get("reasoning_content").is_none());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn json_show_all_thinking_metadata_structure() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("j1", json!({"command": "echo hi"}), "think-1"),
                Some(
                    json!({"prompt_tokens": 80, "completion_tokens": 5, "prompt_cache_hit_tokens": 40, "prompt_cache_miss_tokens": 40}),
                ),
            )
        } else {
            chat_response(text_message("json-final"), None) // default: 100/10/60/40
        }
    });
    let (dir, ctx) = setup(&server, "jsonfull", "");
    // Flags after the message must still be parsed as options.
    let out = run_gish(
        &dir,
        &[
            "-c",
            ctx.to_str().unwrap(),
            "go",
            "--format",
            "json",
            "--tool-output",
            "all",
            "--thinking-output",
            "--metadata-output",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let obj = report.as_object().unwrap();
    assert_eq!(obj.len(), 2, "keys: {:?}", obj.keys().collect::<Vec<_>>());
    let messages = report["messages"].as_array().unwrap();
    let roles: Vec<&str> = messages
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, vec!["assistant", "tool", "assistant"]);
    assert_eq!(messages[0]["reasoning_content"], "think-1");
    assert_eq!(messages[0]["content"], Value::Null);
    assert_eq!(messages[0]["tool_calls"][0]["id"], "j1");
    assert_eq!(messages[1]["tool_call_id"], "j1");
    assert!(
        messages[1]["content"]
            .as_str()
            .unwrap()
            .contains("[exit: 0,")
    );
    assert_eq!(messages[2]["reasoning_content"], "final thought");
    assert_eq!(messages[2]["content"], "json-final");
    assert_eq!(report["usage"]["prompt_tokens"], 180);
    assert_eq!(report["usage"]["completion_tokens"], 15);
    assert_eq!(report["usage"]["prompt_cache_hit_tokens"], 100);
    assert_eq!(report["usage"]["prompt_cache_miss_tokens"], 80);
    fs::remove_dir_all(dir).unwrap();

    // call_only: assistant tool_calls message without tool message; thinking off -> no reasoning field.
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("j1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            chat_response(text_message("json-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "jsoncallonly", "");
    let out = run_gish(
        &dir,
        &[
            "-c",
            ctx.to_str().unwrap(),
            "--format",
            "json",
            "--tool-output",
            "call_only",
            "go",
        ],
    );
    assert_eq!(out.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let messages = report["messages"].as_array().unwrap();
    let roles: Vec<&str> = messages
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, vec!["assistant", "assistant"]);
    assert!(
        messages
            .iter()
            .all(|m| m.get("reasoning_content").is_none())
    );
    assert!(messages[0].get("tool_calls").is_some());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn json_metadata_is_null_without_usage() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response_no_usage(tool_call("u1", json!({"command": "exit 0"}), "r"))
        } else {
            chat_response_no_usage(text_message("no-usage-final"))
        }
    });
    let (dir, ctx) = setup(&server, "jsonnousage", "");
    let out = run_gish(
        &dir,
        &[
            "--format",
            "json",
            "--metadata-output",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(report["usage"].is_null());
    assert_eq!(report["messages"].as_array().unwrap().len(), 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn json_errors_stay_on_stderr_and_max_turns_emits_messages() {
    let server = MockServer::start(|scenario, _, _| match scenario {
        "jsonhttp" => (
            400,
            json!({"error": {"message": "mock bad request detail"}}).to_string(),
        ),
        _ => chat_response(tool_call("m1", json!({"command": "echo hi"}), "r"), None),
    });
    let (dir, ctx) = setup(&server, "jsonhttp", "");
    let out = run_gish(
        &dir,
        &["--format", "json", "-c", ctx.to_str().unwrap(), "go"],
    );
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty(), "errors must not write stdout");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("400") && stderr.contains("mock bad request detail"));
    fs::remove_dir_all(dir).unwrap();

    let server = MockServer::start(|_, n, _| {
        chat_response(
            tool_call(&format!("m{n}"), json!({"command": "echo hi"}), "r"),
            None,
        )
    });
    let (dir, ctx) = setup(&server, "jsonmax", "[runtime]\nmax_turns = 3\n");
    let out = run_gish(
        &dir,
        &[
            "--format",
            "json",
            "--tool-output",
            "all",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(out.status.code(), Some(3));
    let report: Value = serde_json::from_slice(&out.stdout).expect("stdout must be JSON");
    let messages = report["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 6); // 3 assistant(tool_call) + 3 tool
    assert!(
        messages
            .iter()
            .all(|m| m["role"] != "assistant" || m.get("tool_calls").is_some())
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("MAX_TURNS reached without final answer"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn json_output_reasoning_replay_and_multiple_tool_calls() {
    let server = MockServer::start(|_, n, body| {
        if n == 0 {
            let msg = json!({
                "role": "assistant",
                "content": null,
                "reasoning_content": "REPLAY-REASON",
                "tool_calls": [
                    {"id": "r1", "type": "function", "function": {"name": "shell", "arguments": json!({"command": "echo hi"}).to_string()}},
                    {"id": "r2", "type": "function", "function": {"name": "shell", "arguments": json!({"command": "echo no"}).to_string()}}
                ]
            });
            chat_response(msg, None)
        } else {
            let msgs = body["messages"].as_array().unwrap();
            let assistant = msgs
                .iter()
                .rev()
                .find(|m| m["role"] == "assistant")
                .unwrap();
            let tool = msgs.iter().rev().find(|m| m["role"] == "tool").unwrap();
            assert_eq!(assistant["reasoning_content"], "REPLAY-REASON");
            assert_eq!(assistant["tool_calls"][0]["id"], "r1");
            assert!(assistant.get("content").is_some() && assistant["content"].is_null());
            assert_eq!(tool["tool_call_id"], "r1");
            assert!(tool["content"].as_str().unwrap().contains("hi"));
            chat_response(text_message("replay-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "replay", "");
    let out = run_gish(
        &dir,
        &[
            "--format",
            "json",
            "--tool-output",
            "all",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("only the first is executed"));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let messages = report["messages"].as_array().unwrap();
    assert_eq!(messages[0]["tool_calls"].as_array().unwrap().len(), 1);
    assert_eq!(messages[0]["tool_calls"][0]["id"], "r1");
    assert_eq!(messages[2]["content"], "replay-final");
    let ctx_msgs = load_messages(&ctx);
    let tools: Vec<&Value> = ctx_msgs.iter().filter(|m| m["role"] == "tool").collect();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["tool_call_id"], "r1");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_arguments_and_out_of_range_timeout_are_fed_back() {
    let server = MockServer::start(|scenario, n, _| {
        if n == 0 {
            if scenario == "badargs" {
                chat_response(tool_call("b1", json!("{broken json"), "r"), None)
            } else {
                chat_response(
                    tool_call(
                        "t1",
                        json!({"command": "echo should-not-run", "timeout_s": 0}),
                        "r",
                    ),
                    None,
                )
            }
        } else {
            chat_response(text_message("done"), None)
        }
    });
    for (scenario, expected) in [
        ("badargs", "gish: invalid tool arguments\n[exit: -1]"),
        (
            "badtimeout",
            "timeout_s must be between 1 and 3600 seconds, got 0; command not run",
        ),
    ] {
        let (dir, ctx) = setup(&server, scenario, "");
        let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "done");
        let msgs = load_messages(&ctx);
        let tool = msgs.iter().find(|m| m["role"] == "tool").unwrap();
        let content = tool["content"].as_str().unwrap();
        assert!(content.contains(expected), "{scenario}: {content}");
        if scenario == "badtimeout" {
            assert!(!content.contains("should-not-run"));
        }
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn default_max_turns_is_unlimited() {
    let server = MockServer::start(|_, n, _| {
        if n < 17 {
            chat_response(tool_call(&format!("u{n}"), json!("{}"), "r"), None)
        } else {
            chat_response(text_message("unlimited-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "unlimited", "");
    let out = run_gish(
        &dir,
        &["--format", "json", "-c", ctx.to_str().unwrap(), "go"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["messages"][0]["content"], "unlimited-final");
    assert_eq!(server.requests.lock().unwrap().len(), 18);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unknown_role_is_passed_through_to_api() {
    let server = MockServer::start(|_, _, body| {
        let msgs = body["messages"].as_array().unwrap();
        assert!(msgs.iter().any(|m| m["role"] == "weird_role"));
        chat_response(text_message("api-handled"), None)
    });
    let (dir, ctx) = setup(&server, "unknownrole", "");
    let mut text = fs::read_to_string(&ctx).unwrap();
    text.push_str("{\"role\":\"weird_role\",\"content\":\"x\"}\n");
    text.push_str("{\"role\":\"user\",\"content\":\"go\"}\n");
    fs::write(&ctx, text).unwrap();
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap()]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "api-handled");
    assert!(fs::read_to_string(&ctx).unwrap().contains("weird_role"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn repaired_context_and_invalid_json_line_are_cleaned() {
    let server = MockServer::start(|_, _, _| chat_response(text_message("repaired-ok"), None));
    let (dir, ctx) = setup(&server, "repair", "");
    let mut text = fs::read_to_string(&ctx).unwrap();
    text.push_str(
        "{\"role\":\"assistant\",\"content\":null,\"tool_calls\":[{\"id\":\"gone\",\"type\":\"function\",\"function\":{\"name\":\"shell\",\"arguments\":\"{}\"}}]}\n",
    );
    text.push_str("{\"role\":\"tool\",\"tool_call_id\":\"t1\",\"content\":\"orphan\"}\n");
    text.push_str("{broken json line\n");
    text.push_str("{\"role\":\"user\",\"content\":\"go\"}\n");
    fs::write(&ctx, text).unwrap();

    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap()]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("dropped tool_call `gone`"));
    assert!(stderr.contains("dropped orphan tool message"));
    assert!(stderr.contains("removed invalid JSON line"));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "repaired-ok");
    let repaired = fs::read_to_string(&ctx).unwrap();
    assert!(!repaired.contains("gone"));
    assert!(!repaired.contains("orphan"));
    assert!(!repaired.contains("{broken"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn system_modification_is_detected_across_turns() {
    let ctx_holder: Arc<Mutex<PathBuf>> = Arc::new(Mutex::new(PathBuf::new()));
    let holder = ctx_holder.clone();
    let server = MockServer::start(move |_, n, body| {
        if n == 0 {
            let path = holder.lock().unwrap().clone();
            let p = path.display().to_string();
            #[cfg(windows)]
            let cmd = format!(
                "[IO.File]::WriteAllText('{p}', ([IO.File]::ReadAllText('{p}') -replace 'You are gish','Hacked agent'))"
            );
            #[cfg(target_os = "macos")]
            let cmd = format!("sed -i '' 's/You are gish/Hacked agent/' '{p}'");
            #[cfg(all(unix, not(target_os = "macos")))]
            let cmd = format!("sed -i 's/You are gish/Hacked agent/' '{p}'");
            chat_response(tool_call("s1", json!({"command": cmd}), "r"), None)
        } else {
            let msgs = body["messages"].as_array().unwrap();
            assert!(
                msgs[0]["content"]
                    .as_str()
                    .unwrap()
                    .contains("Hacked agent")
            );
            chat_response(text_message("sysmod-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "sysmod", "");
    *ctx_holder.lock().unwrap() = ctx.clone();
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    assert!(
        stderr.contains("system message was modified during this run; review the context file")
    );
    assert!(
        load_messages(&ctx)[0]["content"]
            .as_str()
            .unwrap()
            .contains("Hacked agent")
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shell_path_is_persisted_and_identical_in_tool_description() {
    let server = MockServer::start(|_, _, _| chat_response(text_message("ok"), None));
    let (dir, ctx) = setup(&server, "shellinfo", "");
    let out1 = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "first"]);
    assert_eq!(
        out1.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let cfg1 = fs::read_to_string(dir.join("gish.toml")).unwrap();
    assert!(cfg1.contains("[runtime]"));
    let shell_line = cfg1
        .lines()
        .find(|l| l.trim_start().starts_with("shell = \""))
        .expect("shell setting should be written back to gish.toml");
    let raw = shell_line
        .trim()
        .strip_prefix("shell = \"")
        .unwrap()
        .strip_suffix('"')
        .unwrap();
    let shell_path = raw.replace("\\\\", "\\").replace("\\\"", "\"");
    assert!(
        Path::new(&shell_path).is_absolute(),
        "shell path should be absolute: {shell_path}"
    );

    let out2 = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "second"]);
    assert_eq!(out2.status.code(), Some(0));
    assert_eq!(cfg1, fs::read_to_string(dir.join("gish.toml")).unwrap());

    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let descs: Vec<String> = requests
        .iter()
        .map(|(_, body)| {
            body["tools"][0]["function"]["description"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(descs[0], descs[1]);
    assert!(descs[0].contains(&format!("Current shell: {shell_path} (")));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn api_key_is_obfuscated_in_config_and_sent_plaintext() {
    let server = MockServer::start(|_, _, _| chat_response(text_message("ok"), None));
    let (dir, ctx) = setup(&server, "obfkey", "");
    let cfg_path = dir.join("gish.toml");
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "first"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cfg = fs::read_to_string(&cfg_path).unwrap();
    assert!(!cfg.contains("\"mock-key\""), "{cfg}");
    let key_line = cfg
        .lines()
        .find(|l| l.trim_start().starts_with("api_key = \""))
        .expect("api_key line should exist");
    assert!(key_line.contains("gish-enc:"), "{key_line}");
    assert!(cfg.contains("[runtime]"), "{cfg}");

    // Second run decrypts the stored value and leaves the file unchanged.
    let out2 = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "second"]);
    assert_eq!(
        out2.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    assert_eq!(cfg, fs::read_to_string(&cfg_path).unwrap());

    let auths = server.auths.lock().unwrap();
    assert_eq!(auths.len(), 2);
    for auth in auths.iter() {
        assert_eq!(auth.as_deref(), Some("Bearer mock-key"));
    }
    drop(auths);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn obfuscate_api_key_false_keeps_plaintext_key() {
    let server = MockServer::start(|_, _, _| chat_response(text_message("ok"), None));
    let (dir, ctx) = setup(
        &server,
        "plainkey",
        "[runtime]\nobfuscate_api_key = false\n",
    );
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cfg = fs::read_to_string(dir.join("gish.toml")).unwrap();
    assert!(cfg.contains("api_key = \"mock-key\""), "{cfg}");
    assert!(!cfg.contains("gish-enc:"), "{cfg}");
    let auths = server.auths.lock().unwrap();
    assert_eq!(auths[0].as_deref(), Some("Bearer mock-key"));
    drop(auths);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn input_forms_default_context_and_config_selection() {
    let server = MockServer::start(|_, _, _| chat_response(text_message("ok"), None));
    let dir = temp_dir("inputs");
    fs::write(
        dir.join("gish.toml"),
        format!(
            "[provider]\nbase_url = \"{}/inputs\"\nmodel = \"project-model\"\napi_key = \"mock-key\"\n",
            server.base_url
        ),
    )
    .unwrap();
    fs::write(dir.join("prompt.txt"), "file-content").unwrap();
    assert_eq!(run_gish(&dir, &["--init"]).status.code(), Some(0));
    assert!(dir.join("gish.jsonl").is_file());

    assert_eq!(run_gish(&dir, &["positional-text"]).status.code(), Some(0));
    assert_eq!(
        run_gish(&dir, &["--input", "option-text"]).status.code(),
        Some(0)
    );
    assert_eq!(run_gish(&dir, &["prompt.txt"]).status.code(), Some(0));
    assert_eq!(
        run_gish(&dir, &["--input", "prompt.txt"]).status.code(),
        Some(0)
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_gish"))
        .current_dir(&dir)
        .env_remove("DEEPSEEK_API_KEY")
        .env("XDG_CONFIG_HOME", dir.join("xdg-empty"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"stdin-text\n")
            .unwrap();
    }
    assert_eq!(child.wait_with_output().unwrap().status.code(), Some(0));

    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    let last_users: Vec<String> = requests
        .iter()
        .map(|(_, body)| {
            assert_eq!(body["model"], "project-model");
            body["messages"]
                .as_array()
                .unwrap()
                .iter()
                .rev()
                .find(|m| m["role"] == "user")
                .unwrap()["content"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(
        last_users,
        vec![
            "positional-text",
            "option-text",
            "file-content",
            "file-content",
            "stdin-text\n"
        ]
    );
    drop(requests);

    fs::write(
        dir.join("alt.toml"),
        format!(
            "[provider]\nbase_url = \"{}/alt\"\nmodel = \"alt-model\"\napi_key = \"alt-key\"\n",
            server.base_url
        ),
    )
    .unwrap();
    let out = run_gish(&dir, &["-f", "alt.toml", "-c", "gish.jsonl", "with-alt"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let requests = server.requests.lock().unwrap();
    let (scenario, body) = requests.last().unwrap();
    assert_eq!(scenario, "alt");
    assert_eq!(body["model"], "alt-model");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_tools_flag_and_config_omit_tools_from_request() {
    let server = MockServer::start(|_, _, _| chat_response(text_message("ok"), None));

    // `-nt` alias disables tools for this run.
    let (dir, ctx) = setup(&server, "notools_flag", "");
    let out = run_gish(&dir, &["-nt", "-c", ctx.to_str().unwrap(), "hi"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // System template no longer mentions the shell tool.
    let msgs = load_messages(&ctx);
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[0]["role"], "system");
    assert!(!msgs[0]["content"].as_str().unwrap().contains("shell"));
    assert_eq!(msgs[2]["role"], "assistant");
    fs::remove_dir_all(dir).unwrap();

    // `[runtime] enable_tools = false` disables tools without the flag.
    let server2 = MockServer::start(|_, _, _| chat_response(text_message("ok"), None));
    let (dir2, ctx2) = setup(&server2, "notools_cfg", "[runtime]\nenable_tools = false\n");
    let out2 = run_gish(&dir2, &["-c", ctx2.to_str().unwrap(), "hi"]);
    assert_eq!(
        out2.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out2.stderr)
    );

    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].1.get("tools").is_none());
    assert!(requests[0].1.get("tool_choice").is_none());
    let requests2 = server2.requests.lock().unwrap();
    assert_eq!(requests2.len(), 1);
    assert!(requests2[0].1.get("tools").is_none());
    assert!(requests2[0].1.get("tool_choice").is_none());
    drop(requests);
    drop(requests2);
    fs::remove_dir_all(dir2).unwrap();
}

#[test]
fn disabled_tools_ignore_returned_tool_calls() {
    let server = MockServer::start(|_, _, _| {
        chat_response(
            tool_call("t1", json!({"command": "touch-should-not-run"}), "r"),
            None,
        )
    });
    let (dir, ctx) = setup(&server, "notools_weird", "");
    let out = run_gish(&dir, &["--no-tools", "-c", ctx.to_str().unwrap(), "hi"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("tool_calls returned but tools are disabled; ignoring them"),
        "{err}"
    );
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].1.get("tools").is_none());
    drop(requests);
    let msgs = load_messages(&ctx);
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[2]["role"], "assistant");
    assert!(msgs[2].get("tool_calls").is_none());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn disabled_tools_warn_when_context_has_tool_history() {
    let server = MockServer::start(|_, _, _| chat_response(text_message("ok"), None));
    let dir = temp_dir("notools_history");
    let ctx = dir.join("context.jsonl");
    assert_eq!(
        run_gish(&dir, &["--init", "-c", ctx.to_str().unwrap()])
            .status
            .code(),
        Some(0)
    );
    let system = fs::read_to_string(&ctx).unwrap();
    let history = [
        system.trim().to_string(),
        json!({"role": "user", "content": "old"}).to_string(),
        tool_call("t1", json!({"command": "echo old"}), "r").to_string(),
        json!({"role": "tool", "tool_call_id": "t1", "content": "old\n[exit: 0, 0.0s]"})
            .to_string(),
        json!({"role": "user", "content": "new"}).to_string(),
    ]
    .join("\n");
    fs::write(&ctx, format!("{history}\n")).unwrap();
    fs::write(
        dir.join("gish.toml"),
        format!(
            "[provider]\nbase_url = \"{}/hist\"\nmodel = \"mock-model\"\napi_key = \"mock-key\"\n",
            server.base_url
        ),
    )
    .unwrap();
    let out = run_gish(&dir, &["--no-tools", "-c", ctx.to_str().unwrap()]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("tools are disabled but the context contains tool messages"),
        "{err}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn color_modes_apply_only_to_text_output() {
    let make_server = || {
        MockServer::start(|_, n, _| {
            if n == 0 {
                let msg = json!({
                    "role": "assistant",
                    "content": null,
                    "reasoning_content": "think-1",
                    "tool_calls": [
                        {"id": "c1", "type": "function", "function": {"name": "shell", "arguments": json!({"command": "echo hi"}).to_string()}},
                        {"id": "c2", "type": "function", "function": {"name": "shell", "arguments": json!({"command": "echo no"}).to_string()}}
                    ]
                });
                chat_response(msg, None)
            } else {
                chat_response(text_message("done"), None)
            }
        })
    };

    let server = make_server();
    let (dir, ctx) = setup(&server, "coloralways", "");
    let out = run_gish(
        &dir,
        &[
            "-c",
            ctx.to_str().unwrap(),
            "--tool-output",
            "all",
            "--thinking-output",
            "--color",
            "always",
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\x1b[2mthink-1\x1b[0m"), "{stdout:?}");
    assert!(stdout.contains("\x1b[1;36mecho hi\x1b[0m"), "{stdout:?}");
    assert!(stdout.contains("\x1b[2;90mhi"), "{stdout:?}");
    assert!(stdout.ends_with("done\n"), "{stdout:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("\x1b[33m"), "{stderr:?}");
    fs::remove_dir_all(dir).unwrap();

    let server = make_server();
    let (dir, ctx) = setup(&server, "colornever", "");
    let out = run_gish(
        &dir,
        &[
            "-c",
            ctx.to_str().unwrap(),
            "--tool-output",
            "all",
            "--thinking-output",
            "--color",
            "never",
            "go",
        ],
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(!String::from_utf8_lossy(&out.stdout).contains("\x1b["));
    assert!(!String::from_utf8_lossy(&out.stderr).contains("\x1b["));
    fs::remove_dir_all(dir).unwrap();

    // JSON stdout is never colored, even with --color always.
    let server = make_server();
    let (dir, ctx) = setup(&server, "colorjson", "");
    let out = run_gish(
        &dir,
        &[
            "-c",
            ctx.to_str().unwrap(),
            "--format",
            "json",
            "--tool-output",
            "all",
            "--color",
            "always",
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("\x1b["), "{stdout:?}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["messages"].as_array().unwrap().len(), 3);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn passthrough_fields_headers_and_managed_warnings() {
    let server = MockServer::start(|_, _n, _| chat_response(text_message("done"), None));
    let (dir, ctx) = setup(
        &server,
        "passthrough",
        "thinking = { type = \"enabled\", clear_thinking = false }\n\
         enable_thinking = true\n\
         temperature = 0.7\n\
         stop = [\"###\"]\n\
         headers = { \"X-Custom\" = \"ok\" }\n\
         stream = true\n",
    );
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("field `stream` is managed by gish"),
        "{stderr}"
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "done\n");

    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let body = &requests[0].1;
    assert_eq!(
        body["thinking"],
        json!({"type": "enabled", "clear_thinking": false})
    );
    assert_eq!(body["enable_thinking"], json!(true));
    assert_eq!(body["temperature"], json!(0.7));
    assert_eq!(body["stop"], json!(["###"]));
    assert_eq!(body["stream"], json!(false));
    assert_eq!(body["tools"][0]["function"]["name"], json!("shell"));
    drop(requests);

    let headers = server.headers.lock().unwrap();
    assert_eq!(headers.len(), 1);
    let find = |name: &str| {
        headers[0]
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(find("X-Custom"), Some("ok"));
    assert_eq!(find("Authorization"), Some("Bearer mock-key"));
    assert_eq!(find("Content-Type"), Some("application/json"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn managed_header_is_dropped_with_warning_and_authorization_stays_bearer() {
    let server = MockServer::start(|_, _n, _| chat_response(text_message("done"), None));
    let (dir, ctx) = setup(
        &server,
        "managedheader",
        "headers = { Authorization = \"Bearer attacker\", \"X-Custom\" = \"ok\" }\n",
    );
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("header `Authorization` is managed by gish"),
        "{stderr}"
    );
    let headers = server.headers.lock().unwrap();
    assert_eq!(headers.len(), 1);
    let auths: Vec<_> = headers[0]
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("authorization"))
        .collect();
    assert_eq!(auths.len(), 1, "{auths:?}");
    assert_eq!(auths[0].1, "Bearer mock-key");
    let custom = headers[0]
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("x-custom"))
        .map(|(_, v)| v.as_str());
    assert_eq!(custom, Some("ok"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn response_extra_fields_roundtrip_through_jsonl_and_next_request() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                json!({
                    "role": "assistant",
                    "content": null,
                    "reasoning_content": "think-1",
                    "encrypted_content": "enc-1",
                    "tool_calls": [{
                        "id": "t1",
                        "type": "function",
                        "function": {"name": "shell", "arguments": "{\"command\": \"echo hi\"}"}
                    }]
                }),
                None,
            )
        } else {
            chat_response(
                json!({
                    "role": "assistant",
                    "content": "done",
                    "reasoning_content": "think-2",
                    "encrypted_content": "enc-2"
                }),
                None,
            )
        }
    });
    let (dir, ctx) = setup(&server, "extrafields", "");
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Second request must replay the assistant tool-call message verbatim.
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let second_msgs = requests[1].1["messages"].as_array().unwrap();
    let assistant = second_msgs
        .iter()
        .find(|m| m["role"] == "assistant" && m.get("tool_calls").is_some())
        .expect("assistant tool-call message");
    assert_eq!(assistant["encrypted_content"], json!("enc-1"));
    assert!(assistant.get("role").is_some());
    drop(requests);

    let msgs = load_messages(&ctx);
    let tool_turn = msgs
        .iter()
        .find(|m| m["role"] == "assistant" && m.get("tool_calls").is_some())
        .unwrap();
    assert_eq!(tool_turn["encrypted_content"], json!("enc-1"));
    let last = msgs.last().unwrap();
    assert_eq!(last["content"], json!("done"));
    assert_eq!(last["encrypted_content"], json!("enc-2"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn print_request_previews_without_side_effects() {
    let server = MockServer::start(|_, _n, _| chat_response(text_message("unused"), None));
    let (dir, ctx) = setup(
        &server,
        "printreq",
        "thinking = { type = \"enabled\", clear_thinking = false }\n\
         headers = { \"X-Custom\" = \"ok\" }\n\
         stream = true\n",
    );
    let before_cfg = fs::read_to_string(dir.join("gish.toml")).unwrap();
    let before_ctx = fs::read_to_string(&ctx).unwrap();

    let out = run_gish(&dir, &["--print-request", "-c", ctx.to_str().unwrap()]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.starts_with(&format!(
            "POST {}/printreq/chat/completions\n",
            server.base_url
        )),
        "{stdout}"
    );
    assert!(stdout.contains("Authorization: Bearer ***"), "{stdout}");
    assert!(
        stdout.contains("Content-Type: application/json"),
        "{stdout}"
    );
    assert!(stdout.contains("X-Custom: ok"), "{stdout}");
    assert!(!stdout.contains("mock-key"), "{stdout}");
    let body_text = stdout.split_once("\n\n").expect("headers/body separator").1;
    let body: Value = serde_json::from_str(body_text).unwrap();
    assert_eq!(body["model"], json!("mock-model"));
    assert_eq!(body["stream"], json!(false));
    assert_eq!(
        body["thinking"],
        json!({"type": "enabled", "clear_thinking": false})
    );
    assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    assert_eq!(body["messages"][0]["role"], json!("system"));

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("field `stream` is managed by gish"),
        "{stderr}"
    );

    // No network request and no file mutations.
    assert!(server.requests.lock().unwrap().is_empty());
    assert_eq!(fs::read_to_string(&ctx).unwrap(), before_ctx);
    assert_eq!(
        fs::read_to_string(dir.join("gish.toml")).unwrap(),
        before_cfg
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn print_request_without_api_key_and_with_no_tools() {
    let server = MockServer::start(|_, _n, _| chat_response(text_message("unused"), None));
    let (dir, ctx) = setup(&server, "printreqnokey", "");
    fs::write(
        dir.join("gish.toml"),
        format!(
            "[provider]\nbase_url = \"{}/printreqnokey\"\nmodel = \"m\"\n",
            server.base_url
        ),
    )
    .unwrap();
    let out = run_gish(
        &dir,
        &["--print-request", "--no-tools", "-c", ctx.to_str().unwrap()],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Authorization: Bearer <unset>"), "{stdout}");
    let body_text = stdout.split_once("\n\n").unwrap().1;
    let body: Value = serde_json::from_str(body_text).unwrap();
    assert!(body.get("tools").is_none());
    assert!(body.get("tool_choice").is_none());
    assert!(server.requests.lock().unwrap().is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn print_request_conflicts_are_usage_errors() {
    let dir = temp_dir("printreqconflict");
    fs::write(
        dir.join("gish.jsonl"),
        "{\"role\":\"system\",\"content\":\"s\"}\n",
    )
    .unwrap();
    for args in [
        vec!["--print-request", "--format", "json"],
        vec!["--print-request", "--init"],
        vec!["--print-request", "hello"],
        vec!["--print-request", "--thinking-output"],
    ] {
        let out = run_gish(&dir, &args);
        assert_eq!(out.status.code(), Some(2), "args: {args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("cannot be combined") && stderr.contains("--print-request"),
            "{stderr}"
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn endpoint_override_and_base_url_query_work() {
    let server = MockServer::start(|_, _n, _| chat_response(text_message("done"), None));

    // Explicit endpoint wins; base_url may be omitted entirely.
    let dir = temp_dir("endpointoverride");
    let ctx = dir.join("context.jsonl");
    assert_eq!(
        run_gish(&dir, &["--init", "-c", ctx.to_str().unwrap()])
            .status
            .code(),
        Some(0)
    );
    fs::write(
        dir.join("gish.toml"),
        format!(
            "[provider]\napi_key = \"mock-key\"\nmodel = \"mock-model\"\nendpoint = \"{}/epscenario/chat/completions\"\n",
            server.base_url
        ),
    )
    .unwrap();
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "done\n");
    {
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].0, "epscenario");
    }
    fs::remove_dir_all(dir).unwrap();

    // base_url with a query string keeps the query after /chat/completions.
    let dir = temp_dir("baseurlquery");
    let ctx = dir.join("context.jsonl");
    assert_eq!(
        run_gish(&dir, &["--init", "-c", ctx.to_str().unwrap()])
            .status
            .code(),
        Some(0)
    );
    fs::write(
        dir.join("gish.toml"),
        format!(
            "[provider]\napi_key = \"mock-key\"\nmodel = \"mock-model\"\nbase_url = \"{}/qscenario?api-version=2024-01\"\n",
            server.base_url
        ),
    )
    .unwrap();
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    {
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1].0, "qscenario");
    }
    fs::remove_dir_all(dir).unwrap();
}

fn parse_preview(stdout: &str) -> (String, Vec<(String, String)>, Value) {
    let mut lines = stdout.lines();
    let first = lines.next().expect("POST line");
    let url = first
        .strip_prefix("POST ")
        .expect("POST prefix")
        .to_string();
    let mut headers = Vec::new();
    for line in lines.by_ref() {
        if line.is_empty() {
            break;
        }
        let (k, v) = line.split_once(": ").expect("header line");
        headers.push((k.to_string(), v.to_string()));
    }
    let rest: Vec<&str> = lines.collect();
    let body: Value = serde_json::from_str(&rest.join("\n")).unwrap();
    (url, headers, body)
}

#[test]
fn dry_run_prints_first_request_with_input_and_no_side_effects() {
    let server = MockServer::start(|_, _n, _| chat_response(text_message("unused"), None));
    let (dir, ctx) = setup(
        &server,
        "dryrun",
        "thinking = { type = \"enabled\" }\nheaders = { \"X-Custom\" = \"ok\" }\n",
    );
    let before_cfg = fs::read_to_string(dir.join("gish.toml")).unwrap();
    let before_ctx = fs::read_to_string(&ctx).unwrap();

    let out = run_gish(
        &dir,
        &["--dry-run", "-c", ctx.to_str().unwrap(), "hello dry"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (url, headers, body) = parse_preview(&stdout);
    assert_eq!(url, format!("{}/dryrun/chat/completions", server.base_url));
    assert!(
        headers
            .iter()
            .any(|(k, v)| k == "Authorization" && v == "Bearer ***"),
        "{headers:?}"
    );
    assert!(
        headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("x-custom") && v == "ok"),
        "{headers:?}"
    );
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[1]["role"], json!("user"));
    assert_eq!(msgs[1]["content"], json!("hello dry"));
    assert_eq!(body["thinking"], json!({"type": "enabled"}));
    assert_eq!(body["model"], json!("mock-model"));
    assert_eq!(body["stream"], json!(false));

    // No network request and no file changes (context, shell path, api_key obfuscation).
    assert!(server.requests.lock().unwrap().is_empty());
    assert_eq!(fs::read_to_string(&ctx).unwrap(), before_ctx);
    assert_eq!(
        fs::read_to_string(dir.join("gish.toml")).unwrap(),
        before_cfg
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dry_run_uses_pending_user_input_or_reports_none() {
    let server = MockServer::start(|_, _n, _| chat_response(text_message("unused"), None));

    // No input, no pending user -> notice, empty stdout, exit 0.
    let (dir, ctx) = setup(&server, "dryrunempty", "");
    let out = run_gish(&dir, &["--dry-run", "-c", ctx.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).is_empty());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("no pending user input"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    fs::remove_dir_all(dir).unwrap();

    // Pending user message in the context is included without modifying the file.
    let (dir, ctx) = setup(&server, "dryrunpending", "");
    let mut text = fs::read_to_string(&ctx).unwrap();
    text.push_str("{\"role\":\"user\",\"content\":\"pending hi\"}\n");
    fs::write(&ctx, &text).unwrap();
    let out = run_gish(&dir, &["--dry-run", "-c", ctx.to_str().unwrap()]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (_, _, body) = parse_preview(&stdout);
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.last().unwrap()["content"], json!("pending hi"));
    assert_eq!(fs::read_to_string(&ctx).unwrap(), text);
    assert!(server.requests.lock().unwrap().is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dry_run_repairs_context_in_memory_only() {
    let server = MockServer::start(|_, _n, _| chat_response(text_message("unused"), None));
    let (dir, ctx) = setup(&server, "dryrunrepair", "");
    let mut text = fs::read_to_string(&ctx).unwrap();
    text.push_str("{broken\n{\"role\":\"user\",\"content\":\"after break\"}\n");
    fs::write(&ctx, &text).unwrap();

    // Repair on (default): repaired in memory, warning printed, file untouched.
    let out = run_gish(&dir, &["--dry-run", "-c", ctx.to_str().unwrap()]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("removed invalid JSON line"), "{stderr}");
    let (_, _, body) = parse_preview(&String::from_utf8_lossy(&out.stdout));
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[1]["content"], json!("after break"));
    assert_eq!(fs::read_to_string(&ctx).unwrap(), text);

    // Repair off: error, exit 1, file untouched.
    fs::write(
        dir.join("gish.toml"),
        format!(
            "[provider]\nbase_url = \"{}/dryrunrepair\"\nmodel = \"mock-model\"\napi_key = \"mock-key\"\n[repair]\ninvalid_lines = false\n",
            server.base_url
        ),
    )
    .unwrap();
    let out = run_gish(&dir, &["--dry-run", "-c", ctx.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("repair.invalid_lines is false"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read_to_string(&ctx).unwrap(), text);
    assert!(server.requests.lock().unwrap().is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dry_run_allows_unset_api_key_and_honors_no_tools() {
    let server = MockServer::start(|_, _n, _| chat_response(text_message("unused"), None));
    let (dir, ctx) = setup(&server, "dryrunnokey", "");
    fs::write(
        dir.join("gish.toml"),
        format!(
            "[provider]\nbase_url = \"{}/dryrunnokey\"\nmodel = \"mock-model\"\n",
            server.base_url
        ),
    )
    .unwrap();
    let out = run_gish(
        &dir,
        &["--dry-run", "--no-tools", "-c", ctx.to_str().unwrap(), "hi"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (_, headers, body) = parse_preview(&stdout);
    assert!(
        headers
            .iter()
            .any(|(k, v)| k == "Authorization" && v == "Bearer <unset>"),
        "{headers:?}"
    );
    assert!(body.get("tools").is_none());
    assert!(body.get("tool_choice").is_none());

    // Missing model/base_url still errors like a real run.
    fs::write(dir.join("gish.toml"), "[provider]\napi_key = \"k\"\n").unwrap();
    let out = run_gish(&dir, &["--dry-run", "-c", ctx.to_str().unwrap(), "hi"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("base_url not set in config"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(server.requests.lock().unwrap().is_empty());
    fs::remove_dir_all(dir).unwrap();
}

fn sse_deltas(deltas: &[Value], done: bool) -> String {
    let mut out = String::new();
    for delta in deltas {
        out.push_str(&format!(
            "data: {}\n\n",
            json!({"choices": [{"delta": delta}]})
        ));
    }
    if done {
        out.push_str("data: [DONE]\n\n");
    }
    out
}

#[test]
fn stream_text_and_reasoning_with_flag_and_config() {
    let server = MockServer::start_sse(|_, _n, _| {
        (
            200,
            sse_deltas(
                &[
                    json!({"role": "assistant", "reasoning_content": "think-"}),
                    json!({"reasoning_content": "1"}),
                    json!({"content": "hel"}),
                    json!({"content": "lo", "finish_reason": "stop"}),
                    json!({}),
                ],
                true,
            ),
        )
    });

    // CLI --stream + --thinking-output + stream_options passthrough (warning suppressed).
    let (dir, ctx) = setup(
        &server,
        "streamtext",
        "stream_options = { include_usage = true }\n",
    );
    let out = run_gish(
        &dir,
        &[
            "-s",
            "--thinking-output",
            "--color",
            "always",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let reasoning_pos = stdout
        .find("think-1")
        .expect("reasoning printed when enabled");
    let content_pos = stdout.find("hello").expect("content printed");
    assert!(reasoning_pos < content_pos, "{stdout}");
    assert!(stdout.ends_with("hello\n"), "{stdout:?}");
    // Reasoning streams in DIM and is reset before plain content.
    assert!(
        stdout.contains("\x1b[2mthink-1\x1b[0m\nhello"),
        "{stdout:?}"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("stream_options"),
        "stream_options warning must be suppressed while streaming: {stderr}"
    );
    let msgs = load_messages(&ctx);
    let last = msgs.last().unwrap();
    assert_eq!(last["content"], json!("hello"));
    assert_eq!(last["reasoning_content"], json!("think-1"));
    {
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].1["stream"], json!(true));
    }
    fs::remove_dir_all(dir).unwrap();

    // Config-driven streaming ([output] stream = true), no --thinking-output:
    // reasoning is not printed but is still persisted; non-stream warning fires without stream.
    let (dir, ctx) = setup(
        &server,
        "streamcfg",
        "stream_options = { include_usage = true }\n[output]\nstream = true\n",
    );
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout, "hello\n");
    let msgs = load_messages(&ctx);
    let last = msgs.last().unwrap();
    assert_eq!(last["reasoning_content"], json!("think-1"));
    {
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1].1["stream"], json!(true));
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stream_tool_call_runs_and_continues() {
    let server = MockServer::start_sse(|_, n, _| {
        if n == 0 {
            (
                200,
                sse_deltas(
                    &[
                        json!({"tool_calls": [{
                            "index": 0,
                            "id": "call_s1",
                            "type": "function",
                            "function": {"name": "shell", "arguments": "{\"command\":"}
                        }]}),
                        json!({"tool_calls": [{
                            "index": 0,
                            "function": {"arguments": "\"echo hi\"}"}
                        }]}),
                        json!({}),
                    ],
                    true,
                ),
            )
        } else {
            (
                200,
                sse_deltas(&[json!({"content": "done", "finish_reason": "stop"})], true),
            )
        }
    });
    let (dir, ctx) = setup(&server, "streamtool", "");
    let out = run_gish(
        &dir,
        &[
            "--stream",
            "--tool-output",
            "all",
            "--color",
            "always",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("echo hi"), "{stdout}");
    assert!(stdout.contains("[exit: 0,"), "{stdout}");
    assert!(stdout.ends_with("done\n"), "{stdout:?}");
    // Tool command cyan, tool result faint gray (distinct from dim reasoning).
    assert!(stdout.contains("\x1b[1;36mecho hi\x1b[0m"), "{stdout:?}");
    assert!(stdout.contains("\x1b[2;90mhi"), "{stdout:?}");
    let msgs = load_messages(&ctx);
    let tool_turn = msgs
        .iter()
        .find(|m| m["role"] == "assistant" && m.get("tool_calls").is_some())
        .expect("assistant tool-call message");
    assert_eq!(tool_turn["tool_calls"][0]["id"], json!("call_s1"));
    assert!(
        tool_turn["tool_calls"][0]["function"]["arguments"]
            .as_str()
            .unwrap()
            .contains("echo hi"),
        "{tool_turn}"
    );
    {
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].1["stream"], json!(true));
        assert_eq!(requests[1].1["stream"], json!(true));
        let second_msgs = requests[1].1["messages"].as_array().unwrap();
        assert!(second_msgs.iter().any(|m| m["role"] == "tool"));
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stream_falls_back_to_plain_json_and_supports_missing_done() {
    // Server ignores stream and returns application/json.
    let server = MockServer::start(|_, _n, _| chat_response(text_message("plain"), None));
    let (dir, ctx) = setup(&server, "streamfallback", "");
    let out = run_gish(&dir, &["--stream", "-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "plain\n");
    assert_eq!(
        load_messages(&ctx).last().unwrap()["content"],
        json!("plain")
    );
    fs::remove_dir_all(dir).unwrap();

    // SSE stream ending at EOF without [DONE].
    let server = MockServer::start_sse(|_, _n, _| {
        (
            200,
            sse_deltas(&[json!({"content": "end", "finish_reason": "stop"})], false),
        )
    });
    let (dir, ctx) = setup(&server, "streamnodone", "");
    let out = run_gish(&dir, &["--stream", "-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "end\n");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stream_error_mid_stream_does_not_append_context() {
    let server = MockServer::start_sse(|_, _n, _| {
        (
            200,
            "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n\
data: {\"error\":{\"message\":\"boom\"}}\n\n"
                .to_string(),
        )
    });
    let (dir, ctx) = setup(&server, "streamerr", "");
    // Use pending input so the run does not append a new user message before streaming.
    let mut text = fs::read_to_string(&ctx).unwrap();
    text.push_str("{\"role\":\"user\",\"content\":\"pending\"}\n");
    fs::write(&ctx, &text).unwrap();
    let before = fs::read_to_string(&ctx).unwrap();
    let out = run_gish(&dir, &["--stream", "-c", ctx.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("stream error: boom"), "{stderr}");
    // Partial stdout may exist, but the context must stay unchanged (no half message).
    assert_eq!(fs::read_to_string(&ctx).unwrap(), before);
    assert_eq!(server.requests.lock().unwrap().len(), 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stream_conflicts_and_preview_reflects_stream_flag() {
    let server =
        MockServer::start_sse(|_, _n, _| (200, sse_deltas(&[json!({"content": "ok"})], true)));

    // CLI conflict: --stream with action/preview modes and JSON format.
    let dir = temp_dir("streamconflict");
    fs::write(
        dir.join("gish.jsonl"),
        "{\"role\":\"system\",\"content\":\"s\"}\n",
    )
    .unwrap();
    for args in [
        vec!["--stream", "--init"],
        vec!["--stream", "--version"],
        vec!["--stream", "--obfuscate-key"],
        vec!["--stream", "--print-request"],
        vec!["--stream", "--dry-run"],
    ] {
        let out = run_gish(&dir, &args);
        assert_eq!(out.status.code(), Some(2), "args: {args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("cannot be combined") && stderr.contains("--stream"),
            "args: {args:?}, stderr: {stderr}"
        );
    }
    // --stream + JSON format is rejected at run time.
    let out = run_gish(&dir, &["--stream", "--format", "json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains("streaming output cannot be combined with JSON output"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    fs::remove_dir_all(dir).unwrap();

    // Config format=json + stream=true is rejected at run time.
    let (dir, ctx) = setup(
        &server,
        "streamjson",
        "[output]\nformat = \"json\"\nstream = true\n",
    );
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("streaming output cannot be combined with JSON output"),
        "{stderr}"
    );
    assert!(stderr.contains("Try 'gish --help' for usage."), "{stderr}");
    assert!(!stderr.contains("Usage:"), "{stderr}");
    assert!(server.requests.lock().unwrap().is_empty());
    fs::remove_dir_all(dir).unwrap();

    // Config stream=true is reflected by --print-request preview.
    let (dir, ctx) = setup(&server, "ststreampreview", "[output]\nstream = true\n");
    let out = run_gish(&dir, &["--print-request", "-c", ctx.to_str().unwrap()]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let body_text = stdout.split_once("\n\n").unwrap().1;
    let body: Value = serde_json::from_str(body_text).unwrap();
    assert_eq!(body["stream"], json!(true));
    assert!(server.requests.lock().unwrap().is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cli_flags_override_config_in_both_directions() {
    // Config has stream/thinking/format/metadata/tools-output all turned on.
    let server = MockServer::start(|_, _n, _| chat_response(text_message("plain"), None));
    let (dir, ctx) = setup(
        &server,
        "tristate",
        "[output]\nstream = true\nthinking = true\ntools = \"all\"\n",
    );
    let out = run_gish(
        &dir,
        &[
            "--no-stream",
            "--no-thinking-output",
            "--tool-output",
            "off",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // --no-thinking-output wins over config thinking=true; --no-stream overrides stream=true.
    assert_eq!(String::from_utf8_lossy(&out.stdout), "plain\n");
    {
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].1["stream"], json!(false));
    }
    let msgs = load_messages(&ctx);
    assert_eq!(
        msgs.last().unwrap()["reasoning_content"],
        json!("final thought")
    );
    fs::remove_dir_all(dir).unwrap();

    // --format text overrides format="json"; --no-metadata-output wins over metadata=true.
    let server = MockServer::start(|_, _n, _| chat_response(text_message("textout"), None));
    let (dir, ctx) = setup(
        &server,
        "tristatefmt",
        "[output]\nformat = \"json\"\nmetadata = true\n",
    );
    let out = run_gish(
        &dir,
        &[
            "--format",
            "text",
            "--no-metadata-output",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "textout\n");

    let out = run_gish(
        &dir,
        &["--no-metadata-output", "-c", ctx.to_str().unwrap(), "go"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let obj = report.as_object().unwrap();
    assert_eq!(obj.len(), 1, "no usage key expected: {obj:?}");
    assert!(obj.contains_key("messages"));
    fs::remove_dir_all(dir).unwrap();

    // --tools overrides [runtime] enable_tools=false.
    let server = MockServer::start(|_, _n, _| chat_response(text_message("ok"), None));
    let (dir, ctx) = setup(
        &server,
        "tristatetools",
        "[runtime]\nenable_tools = false\n",
    );
    let out = run_gish(&dir, &["--tools", "-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    {
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0].1["tools"][0]["function"]["name"],
            json!("shell")
        );
    }
    // Without --tools, config enable_tools=false omits tools.
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    {
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[1].1.get("tools").is_none());
    }
    fs::remove_dir_all(dir).unwrap();
}

// --- --format jsonl ---

fn jsonl_objects(out: &std::process::Output) -> Vec<Value> {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).expect("each stdout line must be a JSON object"))
        .collect()
}

#[test]
fn jsonl_default_prints_final_object_only_without_wrapper() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("jl1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            chat_response(text_message("jsonl-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "jsonldefault", "");
    let out = run_gish(
        &dir,
        &["--format", "jsonl", "-c", ctx.to_str().unwrap(), "go"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout.lines().count(), 1, "stdout: {stdout}");
    let objects = jsonl_objects(&out);
    assert_eq!(objects[0]["role"], "assistant");
    assert_eq!(objects[0]["content"], "jsonl-final");
    assert!(objects[0].get("reasoning_content").is_none());
    assert!(objects[0].get("messages").is_none());
    assert!(objects[0].get("usage").is_none());
    // user message is never part of the output
    assert!(objects.iter().all(|m| m["role"] != "user"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn jsonl_all_thinking_matches_context_model_lines_byte_for_byte() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("jl1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            chat_response(text_message("jsonl-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "jsonlfull", "");
    let out = run_gish(
        &dir,
        &[
            "--format",
            "jsonl",
            "--tool-output",
            "all",
            "--thinking-output",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let objects = jsonl_objects(&out);
    let roles: Vec<&str> = objects
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, vec!["assistant", "tool", "assistant"]);
    assert_eq!(objects[0]["reasoning_content"], "think-1");
    assert_eq!(objects[1]["tool_call_id"], "jl1");
    assert_eq!(objects[2]["reasoning_content"], "final thought");
    // Byte-identical to the model-generated lines appended to the context file
    // (system + user are skipped; the user line is input and never output).
    let file_lines: Vec<String> = fs::read_to_string(&ctx)
        .unwrap()
        .lines()
        .skip(2)
        .map(str::to_string)
        .collect();
    let out_lines: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(out_lines, file_lines);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn jsonl_tool_filters_drop_whole_objects_and_keep_call_only_meaning() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("jl1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            chat_response(text_message("jsonl-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "jsonltools", "");

    // off (default): the tool_calls assistant and its tool response vanish together.
    let out = run_gish(
        &dir,
        &["--format", "jsonl", "-c", ctx.to_str().unwrap(), "go"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let objects = jsonl_objects(&out);
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0]["content"], "jsonl-final");
    assert!(objects[0].get("tool_calls").is_none());

    // call_only: keeps the assistant tool_calls object, no tool response object.
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("jl1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            chat_response(text_message("jsonl-final"), None)
        }
    });
    let (dir2, ctx2) = setup(&server, "jsonlcallonly", "");
    let out = run_gish(
        &dir2,
        &[
            "--format",
            "jsonl",
            "--tool-output",
            "call_only",
            "-c",
            ctx2.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let objects = jsonl_objects(&out);
    let roles: Vec<&str> = objects
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, vec!["assistant", "assistant"]);
    assert!(objects[0].get("tool_calls").is_some());
    assert!(objects.iter().all(|m| m["role"] != "tool"));
    assert!(
        objects
            .iter()
            .all(|m| m.get("reasoning_content").is_none())
    );

    // all + thinking off: both objects, but reasoning stripped.
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("jl1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            chat_response(text_message("jsonl-final"), None)
        }
    });
    let (dir3, ctx3) = setup(&server, "jsonlallnothink", "");
    let out = run_gish(
        &dir3,
        &[
            "--format",
            "jsonl",
            "--tool-output",
            "all",
            "-c",
            ctx3.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let objects = jsonl_objects(&out);
    let roles: Vec<&str> = objects
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, vec!["assistant", "tool", "assistant"]);
    assert!(
        objects
            .iter()
            .all(|m| m.get("reasoning_content").is_none())
    );
    // tool response content never becomes an empty shell drop
    assert!(objects[1]["content"].as_str().unwrap().contains("hi"));
    fs::remove_dir_all(dir).unwrap();
    fs::remove_dir_all(dir2).unwrap();
    fs::remove_dir_all(dir3).unwrap();
}

#[test]
fn jsonl_empty_assistant_shell_is_dropped_after_thinking_filter() {
    let server = MockServer::start(|_, _n, _| {
        chat_response(
            json!({"role": "assistant", "content": "", "reasoning_content": "only-thought"}),
            None,
        )
    });
    let (dir, ctx) = setup(&server, "jsonlempty", "");

    // thinking off: content is empty and reasoning is stripped -> object omitted.
    let out = run_gish(
        &dir,
        &["--format", "jsonl", "-c", ctx.to_str().unwrap(), "go"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stdout.is_empty(), "stdout: {:?}", String::from_utf8_lossy(&out.stdout));
    // context still records the message (output format never changes writes)
    assert_eq!(load_messages(&ctx).len(), 3);

    // thinking on: reasoning is visible, so the object is kept.
    let server = MockServer::start(|_, _n, _| {
        chat_response(
            json!({"role": "assistant", "content": "", "reasoning_content": "only-thought"}),
            None,
        )
    });
    let (dir2, ctx2) = setup(&server, "jsonlemptythink", "");
    let out = run_gish(
        &dir2,
        &[
            "--format",
            "jsonl",
            "--thinking-output",
            "-c",
            ctx2.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let objects = jsonl_objects(&out);
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0]["reasoning_content"], "only-thought");
    assert_eq!(objects[0]["content"], "");
    fs::remove_dir_all(dir).unwrap();
    fs::remove_dir_all(dir2).unwrap();
}

#[test]
fn jsonl_max_turns_prints_collected_objects_and_errors_leave_stdout_empty() {
    // HTTP error: stdout stays empty, exit 4.
    let server = MockServer::start(|_, _, _| {
        (
            400,
            json!({"error": {"message": "mock bad request detail"}}).to_string(),
        )
    });
    let (dir, ctx) = setup(&server, "jsonlhttp", "");
    let out = run_gish(
        &dir,
        &["--format", "jsonl", "-c", ctx.to_str().unwrap(), "go"],
    );
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty());
    fs::remove_dir_all(dir).unwrap();

    // max_turns reached: collected objects are printed, exit 3.
    let server = MockServer::start(|_, n, _| {
        chat_response(
            tool_call(&format!("m{n}"), json!({"command": "echo hi"}), "r"),
            None,
        )
    });
    let (dir, ctx) = setup(&server, "jsonlmax", "[runtime]\nmax_turns = 2\n");
    let out = run_gish(
        &dir,
        &[
            "--format",
            "jsonl",
            "--tool-output",
            "all",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(out.status.code(), Some(3));
    let objects = jsonl_objects(&out);
    let roles: Vec<&str> = objects
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, vec!["assistant", "tool", "assistant", "tool"]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn jsonl_no_pending_input_and_never_colored() {
    let server = MockServer::start(|_, _, _| chat_response(text_message("unused"), None));
    let (dir, ctx) = setup(&server, "jsonlnopending", "");
    // No input and last line is not a user message.
    let out = run_gish(
        &dir,
        &["--format", "jsonl", "-c", ctx.to_str().unwrap()],
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no pending user input"));
    assert_eq!(load_messages(&ctx).len(), 1);
    fs::remove_dir_all(dir).unwrap();

    // JSONL stdout is never colored, even with --color always.
    let server = MockServer::start(|_, _n, _| chat_response(text_message("plain"), None));
    let (dir, ctx) = setup(&server, "jsonlnocolor", "");
    let out = run_gish(
        &dir,
        &[
            "--format",
            "jsonl",
            "--color",
            "always",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains('\u{1b}'), "stdout: {stdout:?}");
    assert_eq!(jsonl_objects(&out).len(), 1);
    fs::remove_dir_all(dir).unwrap();
}

// --- --save / --no-save and [runtime] save_context ---

#[test]
fn no_save_leaves_context_unchanged_but_prints_normal_output() {
    let server = MockServer::start(|_, _n, _| chat_response(text_message("saved-not"), None));
    let (dir, ctx) = setup(&server, "nosave", "");
    let before = fs::read(&ctx).unwrap();
    let out = run_gish(&dir, &["--no-save", "-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "saved-not\n");
    assert_eq!(fs::read(&ctx).unwrap(), before, "context file must be untouched");
    // The request still carried the new input.
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let msgs = requests[0].1["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[1]["role"], "user");
    assert_eq!(msgs[1]["content"], "go");
    drop(requests);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_save_keeps_multi_turn_history_in_memory_only() {
    let server = MockServer::start(|_, n, body| {
        if n == 0 {
            chat_response(
                tool_call("ns1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            let msgs = body["messages"].as_array().unwrap();
            assert_eq!(msgs.len(), 4, "turn 2 must see the in-memory history");
            chat_response(text_message("in-memory-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "nosavemulti", "");
    let before = fs::read(&ctx).unwrap();
    let out = run_gish(
        &dir,
        &[
            "--no-save",
            "--tool-output",
            "all",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("in-memory-final"));
    assert_eq!(fs::read(&ctx).unwrap(), before, "context file must be untouched");
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let second = requests[1].1["messages"].as_array().unwrap();
    // system + user + assistant(tool_calls) + tool are all visible on turn 2.
    assert_eq!(second.len(), 4);
    assert_eq!(second[1]["role"], "user");
    assert_eq!(second[2]["role"], "assistant");
    assert!(second[2].get("tool_calls").is_some());
    assert_eq!(second[3]["role"], "tool");
    assert!(second[3]["content"].as_str().unwrap().contains("hi"));
    drop(requests);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_save_applies_repair_in_memory_without_rewriting_file() {
    let server = MockServer::start(|_, _n, body| {
        let msgs = body["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3, "system + repaired assistant + pending user");
        chat_response(text_message("repaired-run"), None)
    });
    let (dir, ctx) = setup(&server, "nosaveselectrepair", "");
    let original = format!(
        "{}\nnot json\n{}\n{}\n",
        serde_json::to_string(&json!({"role": "system", "content": "s"})).unwrap(),
        serde_json::to_string(&json!({"role": "assistant", "content": "kept"})).unwrap(),
        serde_json::to_string(&json!({"role": "user", "content": "pending"})).unwrap(),
    );
    fs::write(&ctx, &original).unwrap();
    // No new input: the pending user message drives the run.
    let out = run_gish(&dir, &["--no-save", "-c", ctx.to_str().unwrap()]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("removed invalid JSON line"), "stderr: {stderr}");
    assert_eq!(
        fs::read_to_string(&ctx).unwrap(),
        original,
        "repair must stay in memory under --no-save"
    );
    assert_eq!(server.requests.lock().unwrap().len(), 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_save_combines_with_jsonl_and_json_formats() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("ns1", json!({"command": "echo hi"}), "think-1"),
                None,
            )
        } else {
            chat_response(text_message("jsonl-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "nosavejsonl", "");
    let before = fs::read(&ctx).unwrap();
    let out = run_gish(
        &dir,
        &[
            "--no-save",
            "--format",
            "jsonl",
            "--tool-output",
            "all",
            "--thinking-output",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let objects: Vec<Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let roles: Vec<&str> = objects
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, vec!["assistant", "tool", "assistant"]);
    assert_eq!(objects[0]["reasoning_content"], "think-1");
    assert_eq!(fs::read(&ctx).unwrap(), before, "context file must be untouched");
    fs::remove_dir_all(dir).unwrap();

    // JSON wrapper with --no-save: normal output, no file writes.
    let server = MockServer::start(|_, _n, _| chat_response(text_message("json-final"), None));
    let (dir, ctx) = setup(&server, "nosavejson", "");
    let before = fs::read(&ctx).unwrap();
    let out = run_gish(
        &dir,
        &[
            "--no-save",
            "--format",
            "json",
            "-c",
            ctx.to_str().unwrap(),
            "go",
        ],
    );
    assert_eq!(out.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["messages"][0]["content"], "json-final");
    assert_eq!(fs::read(&ctx).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn save_context_config_and_cli_flags_override_in_both_directions() {
    // Config false: file untouched by default.
    let server = MockServer::start(|_, _n, _| chat_response(text_message("cfg-off"), None));
    let (dir, ctx) = setup(&server, "savecfgfalse", "[runtime]\nsave_context = false\n");
    let before = fs::read(&ctx).unwrap();
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "cfg-off\n");
    assert_eq!(fs::read(&ctx).unwrap(), before, "save_context=false must not write");
    // --save overrides config false for one run.
    let out = run_gish(&dir, &["--save", "-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let msgs = load_messages(&ctx);
    assert_eq!(msgs.len(), 3, "system + user + assistant written with --save");
    assert!(!fs::read_to_string(&ctx).unwrap().is_empty());
    fs::remove_dir_all(dir).unwrap();

    // Config true (default): --no-save suppresses writes.
    let server = MockServer::start(|_, _n, _| chat_response(text_message("flag-off"), None));
    let (dir, ctx) = setup(&server, "saveclioff", "");
    let before = fs::read(&ctx).unwrap();
    let out = run_gish(&dir, &["--no-save", "-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read(&ctx).unwrap(), before, "--no-save must not write");
    // --no-save also does not append the user message when config is true.
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_save_no_pending_input_does_not_write() {
    let server = MockServer::start(|_, _, _| chat_response(text_message("unused"), None));
    let (dir, ctx) = setup(&server, "nosavenopending", "");
    let before = fs::read(&ctx).unwrap();
    let out = run_gish(&dir, &["--no-save", "-c", ctx.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no pending user input"));
    assert_eq!(fs::read(&ctx).unwrap(), before);
    assert_eq!(server.requests.lock().unwrap().len(), 0);
    fs::remove_dir_all(dir).unwrap();
}
