//! Shared helpers for integration tests (mock HTTP server, temp dirs, gish runner).

#![allow(dead_code)]

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

/// One request header list as captured by the mock server.
pub type HeaderList = Vec<(String, String)>;
/// All captured header lists (one per request).
pub type HeadersLog = Arc<Mutex<Vec<HeaderList>>>;
static COUNTER: AtomicUsize = AtomicUsize::new(0);

pub fn temp_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "gish-test-{tag}-{}-{}-{n}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub type Reply = (u16, String);

/// Minimal one-request-at-a-time HTTP server dispatching by URL path prefix.
pub struct MockServer {
    pub base_url: String,
    pub requests: Arc<Mutex<Vec<(String, Value)>>>,
    pub auths: Arc<Mutex<Vec<Option<String>>>>,
    pub headers: HeadersLog,
}

impl MockServer {
    pub fn start<F>(handler: F) -> Self
    where
        F: Fn(&str, usize, &Value) -> Reply + Send + 'static,
    {
        Self::start_with_content_type(handler, "application/json")
    }

    /// Start a mock server whose responses use `text/event-stream`.
    pub fn start_sse<F>(handler: F) -> Self
    where
        F: Fn(&str, usize, &Value) -> Reply + Send + 'static,
    {
        Self::start_with_content_type(handler, "text/event-stream")
    }

    fn start_with_content_type<F>(handler: F, content_type: &'static str) -> Self
    where
        F: Fn(&str, usize, &Value) -> Reply + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let auths = Arc::new(Mutex::new(Vec::new()));
        let auth_log = auths.clone();
        let headers_log_all = Arc::new(Mutex::new(Vec::new()));
        let headers_log = headers_log_all.clone();
        let log = requests.clone();
        std::thread::spawn(move || {
            let mut counts: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            for stream in listener.incoming() {
                let Ok(stream) = stream else { break };
                let Some((path, body, headers)) = read_request(stream.try_clone().unwrap()) else {
                    continue;
                };
                let auth = headers
                    .iter()
                    .find_map(|(k, v)| k.eq_ignore_ascii_case("authorization").then(|| v.clone()));
                headers_log.lock().unwrap().push(headers);
                let scenario = path
                    .trim_start_matches('/')
                    .split('/')
                    .next()
                    .unwrap_or("")
                    .to_string();
                let n = *counts.get(&scenario).unwrap_or(&0);
                counts.insert(scenario.clone(), n + 1);
                log.lock().unwrap().push((scenario.clone(), body.clone()));
                auth_log.lock().unwrap().push(auth);
                let (status, payload) = handler(&scenario, n, &body);
                write_response(stream, status, &payload, content_type);
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            requests,
            auths,
            headers: headers_log_all,
        }
    }
}

pub fn read_request(mut stream: TcpStream) -> Option<(String, Value, HeaderList)> {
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
    let headers: HeaderList = head
        .lines()
        .skip(1)
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            Some((k.trim().to_string(), v.trim().to_string()))
        })
        .collect();
    let body = serde_json::from_slice(&buf[header_end..header_end + content_length]).ok()?;
    Some((path, body, headers))
}

fn write_response(mut stream: TcpStream, status: u16, payload: &str, content_type: &str) {
    let reason = if status == 200 { "OK" } else { "Error" };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

pub fn chat_response(message: Value, usage: Option<Value>) -> Reply {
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

pub fn tool_call(id: &str, args: Value, reasoning: &str) -> Value {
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

pub fn text_message(content: &str) -> Value {
    json!({"role": "assistant", "content": content, "reasoning_content": "final thought"})
}

pub fn run_gish(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gish"))
        .args(args)
        .current_dir(dir)
        .env_remove("DEEPSEEK_API_KEY")
        .env("XDG_CONFIG_HOME", dir.join("xdg-empty"))
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

/// Captured stderr as UTF-8 text.
pub fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Captured stdout as UTF-8 text.
pub fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

pub fn load_messages(ctx: &Path) -> Vec<Value> {
    fs::read_to_string(ctx)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}
