//! End-to-end loop tests against a local mock Chat Completions server (no network, no API quota).

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "gish-mock-e2e-{tag}-{}-{}-{n}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

type Reply = (u16, String);

/// Minimal one-request-at-a-time HTTP server dispatching by URL path prefix.
struct MockServer {
    base_url: String,
    requests: Arc<Mutex<Vec<(String, Value)>>>,
}

impl MockServer {
    fn start<F>(handler: F) -> Self
    where
        F: Fn(&str, usize, &Value) -> Reply + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = requests.clone();
        std::thread::spawn(move || {
            let mut counts: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            for stream in listener.incoming() {
                let Ok(stream) = stream else { break };
                let Some((path, body)) = read_request(stream.try_clone().unwrap()) else {
                    continue;
                };
                let scenario = path
                    .trim_start_matches('/')
                    .split('/')
                    .next()
                    .unwrap_or("")
                    .to_string();
                let n = *counts.get(&scenario).unwrap_or(&0);
                counts.insert(scenario.clone(), n + 1);
                log.lock().unwrap().push((scenario.clone(), body.clone()));
                let (status, payload) = handler(&scenario, n, &body);
                write_response(stream, status, &payload);
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            requests,
        }
    }
}

fn read_request(mut stream: TcpStream) -> Option<(String, Value)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let path = head.lines().next()?.split_whitespace().nth(1)?.to_string();
    let content_length: usize = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())
                .flatten()
        })
        .unwrap_or(0);
    while buf.len() < header_end + content_length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = serde_json::from_slice(&buf[header_end..header_end + content_length]).ok()?;
    Some((path, body))
}

fn write_response(mut stream: TcpStream, status: u16, payload: &str) {
    let reason = if status == 200 { "OK" } else { "Error" };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn chat_response(message: Value, usage: Option<Value>) -> Reply {
    let usage = usage.unwrap_or(json!({
        "prompt_tokens": 100,
        "completion_tokens": 10,
        "prompt_cache_hit_tokens": 60,
        "prompt_cache_miss_tokens": 40
    }));
    (
        200,
        json!({"choices": [{"message": message}], "usage": usage}).to_string(),
    )
}

fn tool_call(id: &str, args: Value, reasoning: &str) -> Value {
    json!({
        "role": "assistant",
        "content": null,
        "reasoning_content": reasoning,
        "tool_calls": [{
            "id": id,
            "type": "function",
            "function": {"name": "shell", "arguments": args.to_string()}
        }]
    })
}

fn text_message(content: &str) -> Value {
    json!({"role": "assistant", "content": content, "reasoning_content": "final thought"})
}

fn run_gish(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gish"))
        .args(args)
        .current_dir(dir)
        .env_remove("DEEPSEEK_API_KEY")
        .env("XDG_CONFIG_HOME", dir.join("xdg-empty"))
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn setup(
    server: &MockServer,
    scenario: &str,
    provider_extra: &str,
    gish_extra: &str,
) -> (PathBuf, PathBuf) {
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
            "[provider]\nbase_url = \"{}/{scenario}\"\napi_key = \"mock-key\"\n{provider_extra}\n[gish]\n{gish_extra}",
            server.base_url
        ),
    )
    .unwrap();
    (dir, ctx)
}

fn run_agent(dir: &Path, ctx: &Path) -> Output {
    run_gish(dir, &["-c", ctx.to_str().unwrap(), "--verbose", "go"])
}

fn load_messages(ctx: &Path) -> Vec<Value> {
    fs::read_to_string(ctx)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn max_turns_exits_3_and_persists_each_turn() {
    let server = MockServer::start(|_, n, _| {
        chat_response(
            tool_call(
                &format!("c{n}"),
                json!({"command": "echo hi"}),
                &format!("r{n}"),
            ),
            None,
        )
    });
    let (dir, ctx) = setup(&server, "max", "", "max_turns = 3\n");
    let out = run_agent(&dir, &ctx);
    assert_eq!(
        out.status.code(),
        Some(3),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("MAX_TURNS reached without final answer"));
    assert_eq!(stderr.matches("cache=60/100(60.0%)").count(), 3);
    assert!(out.stdout.is_empty());
    let msgs = load_messages(&ctx);
    // system + user + 3 * (assistant + tool)
    assert_eq!(msgs.len(), 8);

    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    for (_, body) in requests.iter() {
        assert_eq!(body["tools"][0]["function"]["name"], "shell");
        assert_eq!(body["tool_choice"], "auto");
        assert_eq!(body["stream"], false);
        assert!(body.get("temperature").is_none());
        assert!(body.get("thinking").is_none());
        assert!(body.get("reasoning_effort").is_none());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn multiple_tool_calls_executes_only_first_with_warning() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                json!({
                    "role": "assistant",
                    "content": null,
                    "reasoning_content": "multi-reason",
                    "tool_calls": [
                        {"id": "m1", "type": "function", "function": {"name": "shell", "arguments": json!({"command": "echo a"}).to_string()}},
                        {"id": "m2", "type": "function", "function": {"name": "shell", "arguments": json!({"command": "echo b"}).to_string()}}
                    ]
                }),
                None,
            )
        } else {
            chat_response(text_message("multi-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "multi", "", "");
    let out = run_agent(&dir, &ctx);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "multi-final");
    assert!(String::from_utf8_lossy(&out.stderr).contains("only the first is executed"));

    let msgs = load_messages(&ctx);
    let assistants: Vec<&Value> = msgs.iter().filter(|m| m["role"] == "assistant").collect();
    let tools: Vec<&Value> = msgs.iter().filter(|m| m["role"] == "tool").collect();
    assert_eq!(assistants[0]["tool_calls"].as_array().unwrap().len(), 1);
    assert_eq!(assistants[0]["tool_calls"][0]["id"], "m1");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["tool_call_id"], "m1");
    assert!(tools[0]["content"].as_str().unwrap().contains('a'));
    assert_eq!(
        assistants.last().unwrap()["reasoning_content"],
        "final thought"
    );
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

    let (dir, ctx) = setup(&server, "badargs", "", "");
    let out = run_agent(&dir, &ctx);
    assert_eq!(out.status.code(), Some(0));
    let msgs = load_messages(&ctx);
    let tool = msgs.iter().find(|m| m["role"] == "tool").unwrap();
    assert_eq!(
        tool["content"],
        "exit_code: -1\nstderr: gish: invalid tool arguments"
    );
    fs::remove_dir_all(dir).unwrap();

    let (dir, ctx) = setup(&server, "badtimeout", "", "");
    let out = run_agent(&dir, &ctx);
    assert_eq!(out.status.code(), Some(0));
    let msgs = load_messages(&ctx);
    let tool = msgs.iter().find(|m| m["role"] == "tool").unwrap();
    let content = tool["content"].as_str().unwrap();
    assert!(
        content.contains("timeout_s must be between 1 and 3600 seconds, got 0; command not run"),
        "{content}"
    );
    assert!(!content.contains("should-not-run"), "{content}");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn http_error_and_malformed_response_map_to_exit_codes() {
    let server = MockServer::start(|scenario, _, _| match scenario {
        "http400" => (
            400,
            json!({"error": {"message": "mock bad request detail"}}).to_string(),
        ),
        _ => (200, "this is not json".to_string()),
    });

    let (dir, ctx) = setup(&server, "http400", "", "");
    let out = run_agent(&dir, &ctx);
    assert_eq!(out.status.code(), Some(4));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("400") && stderr.contains("mock bad request detail"),
        "{stderr}"
    );
    fs::remove_dir_all(dir).unwrap();

    let (dir, ctx) = setup(&server, "badjson", "", "");
    let out = run_agent(&dir, &ctx);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("invalid provider response") && stderr.contains("this is not json"),
        "{stderr}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reasoning_replay_effort_and_nested_usage() {
    let server = MockServer::start(|scenario, n, body| {
        if scenario == "effort" {
            return chat_response(text_message("effort-ok"), None);
        }
        if n == 0 {
            return chat_response(
                tool_call("r1", json!({"command": "echo hi"}), "REPLAY-REASON"),
                Some(
                    json!({"prompt_tokens": 20, "prompt_cache_hit_tokens": 8, "prompt_cache_miss_tokens": 12}),
                ),
            );
        }
        // Verify the second request replays reasoning_content and tool_call_id correctly.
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
        chat_response(
            text_message("replay-final"),
            Some(json!({"prompt_tokens": 14, "prompt_tokens_details": {"cached_tokens": 5}})),
        )
    });

    let (dir, ctx) = setup(&server, "replay", "", "");
    let out = run_agent(&dir, &ctx);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "replay-final");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("cache=8/20(40.0%)"), "{stderr}");
    assert!(stderr.contains("cache=5/14(35.7%)"), "{stderr}");
    fs::remove_dir_all(dir).unwrap();

    let (dir, ctx) = setup(&server, "effort", "reasoning_effort = \"high\"\n", "");
    let out = run_agent(&dir, &ctx);
    assert_eq!(out.status.code(), Some(0));
    let requests = server.requests.lock().unwrap();
    let (_, body) = requests.iter().find(|(s, _)| s == "effort").unwrap();
    assert_eq!(body["reasoning_effort"], "high");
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
            #[cfg(not(windows))]
            let cmd = format!("sed -i 's/You are gish/Hacked agent/' '{p}'");
            chat_response(tool_call("s1", json!({"command": cmd}), "r"), None)
        } else {
            let msgs = body["messages"].as_array().unwrap();
            assert!(
                msgs[0]["content"]
                    .as_str()
                    .unwrap()
                    .contains("Hacked agent"),
                "second turn should reload the edited system message"
            );
            chat_response(text_message("sysmod-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "sysmod", "", "");
    *ctx_holder.lock().unwrap() = ctx.clone();
    let out = run_agent(&dir, &ctx);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    assert!(
        stderr.contains("system message was modified during this run; review the context file"),
        "{stderr}"
    );
    let first = &load_messages(&ctx)[0];
    assert!(first["content"].as_str().unwrap().contains("Hacked agent"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn repaired_context_is_sent_cleanly_to_provider() {
    let server = MockServer::start(|_, _, body| {
        let msgs = body["messages"].as_array().unwrap();
        assert_eq!(
            msgs.len(),
            2,
            "orphan tool messaging should have been repaired: {msgs:?}"
        );
        assert_eq!(msgs[0]["role"], "system");
        assert_eq!(msgs[1]["role"], "user");
        chat_response(text_message("repaired-ok"), None)
    });
    let (dir, ctx) = setup(&server, "repair", "", "");
    let mut text = fs::read_to_string(&ctx).unwrap();
    text.push_str(
        "{\"role\":\"assistant\",\"content\":null,\"tool_calls\":[{\"id\":\"gone\",\"type\":\"function\",\"function\":{\"name\":\"shell\",\"arguments\":\"{}\"}}]}\n",
    );
    text.push_str("{\"role\":\"tool\",\"tool_call_id\":\"t1\",\"content\":\"out\"}\n");
    text.push_str("{\"role\":\"tool\",\"tool_call_id\":\"orphan\",\"content\":\"out2\"}\n");
    fs::write(&ctx, text).unwrap();

    let out = run_agent(&dir, &ctx);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "repaired-ok");
    let prepared_again = load_messages(&ctx);
    // system + user(from run) + repaired-ok assistant: the dangling assistant was dropped, tool kept
    assert!(prepared_again.iter().all(|m| m["role"] != "tool"));
    fs::remove_dir_all(dir).unwrap();
}

fn run_gish_stdin(dir: &Path, args: &[&str], input: &str) -> Output {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_gish"))
        .args(args)
        .current_dir(dir)
        .env_remove("DEEPSEEK_API_KEY")
        .env("XDG_CONFIG_HOME", dir.join("xdg-empty"))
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

#[test]
fn input_forms_default_context_and_config_selection() {
    let server = MockServer::start(|_, _, _| chat_response(text_message("ok"), None));
    let dir = temp_dir("inputs");
    fs::write(
        dir.join("gish.toml"),
        format!(
            "[provider]\nbase_url = \"{}/inputs\"\nmodel = \"project-model\"\napi_key = \"mock-key\"\n[gish]\n",
            server.base_url
        ),
    )
    .unwrap();
    fs::write(dir.join("prompt.txt"), "file-content").unwrap();
    assert_eq!(run_gish(&dir, &["--init"]).status.code(), Some(0));
    assert!(dir.join("gish.jsonl").is_file());

    // Default context gish.jsonl is used; options come before the message.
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
    assert_eq!(
        run_gish_stdin(&dir, &[], "stdin-text\n").status.code(),
        Some(0)
    );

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

    // --config selects another file (and skips the project gish.toml).
    fs::write(
        dir.join("alt.toml"),
        format!(
            "[provider]\nbase_url = \"{}/alt\"\nmodel = \"alt-model\"\napi_key = \"alt-key\"\n[gish]\n",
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
fn config_verbose_and_max_tokens_are_applied() {
    let server = MockServer::start(|_, _, body| {
        assert_eq!(body["max_tokens"], 123);
        chat_response(text_message("cfg-ok"), None)
    });
    let (dir, ctx) = setup(&server, "cfgopts", "max_tokens = 123\n", "verbose = true\n");
    // No --verbose flag: verbose comes from gish.toml.
    let out = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("cache=60/100(60.0%)"),
        "usage should be printed via config verbose: {stderr}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shell_path_is_persisted_and_identical_in_tool_description() {
    let server = MockServer::start(|_, _, _| chat_response(text_message("ok"), None));
    let (dir, ctx) = setup(&server, "shellinfo", "", "");
    let out1 = run_gish(&dir, &["-c", ctx.to_str().unwrap(), "first"]);
    assert_eq!(
        out1.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let cfg1 = fs::read_to_string(dir.join("gish.toml")).unwrap();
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
    assert_eq!(
        out2.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    let cfg2 = fs::read_to_string(dir.join("gish.toml")).unwrap();
    assert_eq!(cfg1, cfg2, "config should be stable across runs");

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
    assert_eq!(descs[0], descs[1], "tool description must stay identical");
    assert!(
        descs[0].contains(&format!("Current shell: {shell_path} (")),
        "desc: {}",
        descs[0]
    );
    assert!(descs[0].contains("Execute one shell command locally"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn options_after_message_and_tool_display_flags() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("d1", json!({"command": "echo hi"}), "r"),
                Some(
                    json!({"prompt_tokens": 80, "completion_tokens": 5, "prompt_cache_hit_tokens": 40, "prompt_cache_miss_tokens": 40}),
                ),
            )
        } else {
            chat_response(text_message("display-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "display", "", "");
    // Options after the message must still be parsed as options, and -v must
    // not become part of the user message.
    let out = run_gish(
        &dir,
        &[
            "-c",
            ctx.to_str().unwrap(),
            "go",
            "-v",
            "--show-tool-calls",
            "--show-tool-results",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "display-final");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.starts_with('\n'), "{stderr}");
    assert!(stderr.contains("gish: context="), "{stderr}");
    assert!(!stderr.contains("verbose=on"), "{stderr}");
    assert!(stderr.contains("gish: turn=1 request="), "{stderr}");
    assert!(
        stderr.contains("tokens=80/5 cache=40/80(50.0%)"),
        "{stderr}"
    );
    assert!(stderr.contains("gish> echo hi"), "{stderr}");
    assert!(stderr.contains("\n\ntimeout=600s\n\n"), "{stderr}");
    assert!(!stderr.contains("gish<"), "{stderr}");
    assert!(stderr.contains("\n\nhi\n\n"), "{stderr}");
    assert!(stderr.contains("\n\nexitcode=0 duration="), "{stderr}");
    assert!(stderr.contains("\n\ngish: summary turns=2 "), "{stderr}");
    assert!(stderr.ends_with("\n\n"), "{stderr}");
    assert!(stderr.contains("tokens=180/15"), "{stderr}");
    assert!(stderr.contains("tools=1"), "{stderr}");

    // The context file must contain "go", not "go -v ...".
    let msgs = load_messages(&ctx);
    let users: Vec<&str> = msgs
        .iter()
        .filter(|m| m["role"] == "user")
        .map(|m| m["content"].as_str().unwrap())
        .collect();
    assert_eq!(users, vec!["go"]);
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn json_output_success_schema_and_new_messages_only() {
    let server = MockServer::start(|_, n, _| {
        if n == 0 {
            chat_response(
                tool_call("j1", json!({"command": "echo hi"}), "reason"),
                None,
            )
        } else {
            chat_response(text_message("json-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "jsonok", "", "");
    let out = run_gish(&dir, &["-j", "-c", ctx.to_str().unwrap(), "hello"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).expect("stdout must be JSON");
    let obj = report.as_object().unwrap();
    assert_eq!(obj.len(), 5, "keys: {:?}", obj.keys().collect::<Vec<_>>());
    for key in ["content", "responses", "messages", "tool_results", "error"] {
        assert!(obj.contains_key(key), "missing key {key}");
    }
    assert_eq!(report["content"], "json-final");
    assert!(report["error"].is_null());

    let responses = report["responses"].as_array().unwrap();
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[0]["choices"][0]["message"]["role"], "assistant");
    assert_eq!(responses[0]["usage"]["prompt_tokens"], 100);

    let messages = report["messages"].as_array().unwrap();
    let roles: Vec<&str> = messages
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    // Only messages added during this run: new user + assistant/tool/assistant.
    assert_eq!(roles, vec!["user", "assistant", "tool", "assistant"]);
    assert_eq!(messages[0]["content"], "hello");
    assert_eq!(messages[1]["reasoning_content"], "reason");
    assert_eq!(messages[2]["tool_call_id"], "j1");
    assert!(messages[2]["content"].as_str().unwrap().contains("hi"));

    let tools = report["tool_results"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    let tool = &tools[0];
    assert_eq!(tool["tool_call_id"], "j1");
    assert_eq!(tool["name"], "shell");
    assert_eq!(tool["arguments"], "{\"command\":\"echo hi\"}");
    assert_eq!(tool["command"], "echo hi");
    assert!(tool["timeout_s"].is_null());
    assert_eq!(tool["exit_code"], 0);
    assert_eq!(tool["timed_out"], false);
    assert!(tool["duration_s"].is_number());
    assert!(tool["output"].as_str().unwrap().contains("hi"));
    assert_eq!(tool["output_truncated"], false);

    // Context file only contains messages, no gish JSON wrapper junk.
    let ctx_msgs = load_messages(&ctx);
    assert_eq!(ctx_msgs.len(), 5); // system + user + assistant(tool) + tool + final
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn json_output_embeds_full_truncated_output() {
    #[cfg(windows)]
    let big_cmd = "Write-Output ('x' * 150000)";
    #[cfg(not(windows))]
    let big_cmd = "head -c 150000 /dev/zero | tr '\\0' 'x'";
    let server = MockServer::start(move |_, n, _| {
        if n == 0 {
            chat_response(tool_call("big1", json!({"command": big_cmd}), "r"), None)
        } else {
            chat_response(text_message("big-done"), None)
        }
    });
    let (dir, ctx) = setup(&server, "jsonbig", "", "");
    let out = run_gish(&dir, &["--json", "-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).expect("stdout must be JSON");
    let tool = &report["tool_results"][0];
    assert_eq!(tool["output_truncated"], true);
    let full = tool["output"].as_str().unwrap();
    assert!(full.chars().filter(|c| *c == 'x').count() >= 150_000);
    assert!(!full.contains("output truncated"));
    let tool_msg = report["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool")
        .unwrap();
    let visible = tool_msg["content"].as_str().unwrap();
    assert!(visible.contains("[gish: output truncated, middle omitted]"));
    assert!(visible.chars().count() < full.chars().count());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn json_output_http_error_and_max_turns() {
    let server = MockServer::start(|scenario, _, _| match scenario {
        "jsonhttp" => (
            400,
            json!({"error": {"message": "mock json bad request detail"}}).to_string(),
        ),
        _ => chat_response(tool_call("m1", json!({"command": "echo hi"}), "r"), None),
    });
    let (dir, ctx) = setup(&server, "jsonhttp", "", "");
    let out = run_gish(&dir, &["--json", "-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(out.status.code(), Some(4));
    let report: Value = serde_json::from_slice(&out.stdout).expect("stdout must be JSON");
    assert!(report["content"].is_null());
    assert_eq!(report["error"]["type"], "http");
    assert_eq!(report["error"]["status"], 400);
    assert!(
        report["error"]["body"]
            .as_str()
            .unwrap()
            .contains("mock json bad request detail")
    );
    assert_eq!(report["responses"].as_array().unwrap().len(), 0);
    assert_eq!(report["tool_results"].as_array().unwrap().len(), 0);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("400") && stderr.contains("mock json bad request detail"));
    fs::remove_dir_all(dir).unwrap();

    let server = MockServer::start(|_, n, _| {
        chat_response(
            tool_call(&format!("m{n}"), json!({"command": "echo hi"}), "r"),
            None,
        )
    });
    let (dir, ctx) = setup(&server, "jsonmax", "", "max_turns = 3\n");
    let out = run_gish(&dir, &["--json", "-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(out.status.code(), Some(3));
    let report: Value = serde_json::from_slice(&out.stdout).expect("stdout must be JSON");
    assert!(report["content"].is_null());
    assert_eq!(report["error"]["type"], "max_turns");
    assert_eq!(report["responses"].as_array().unwrap().len(), 3);
    assert_eq!(report["tool_results"].as_array().unwrap().len(), 3);
    // new user + 3 assistant + 3 tool
    assert_eq!(report["messages"].as_array().unwrap().len(), 7);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn default_max_turns_is_unlimited() {
    // 17 rounds would previously exceed MAX_TURNS=16; default is now unlimited.
    let server = MockServer::start(|_, n, _| {
        if n < 17 {
            chat_response(tool_call(&format!("u{n}"), json!("{}"), "r"), None)
        } else {
            chat_response(text_message("unlimited-final"), None)
        }
    });
    let (dir, ctx) = setup(&server, "unlimited", "", "");
    let out = run_gish(&dir, &["--json", "-c", ctx.to_str().unwrap(), "go"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).expect("stdout must be JSON");
    assert_eq!(report["content"], "unlimited-final");
    assert!(report["error"].is_null());
    assert_eq!(report["responses"].as_array().unwrap().len(), 18);
    assert_eq!(report["tool_results"].as_array().unwrap().len(), 17);
    fs::remove_dir_all(dir).unwrap();
}
