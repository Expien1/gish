//! Shell detection and command execution.
//!
//! Independent of HTTP/JSON/CLI so it can be tested in isolation. Every command
//! runs in a fresh process with stdin from the null device, stdout and stderr
//! merged, killed as a process tree on timeout, and middle-truncated when huge.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::types::ShellOutput;

/// Default per-command timeout in seconds.
pub const DEFAULT_TIMEOUT_S: u64 = 600;
/// Hard upper bound for `timeout_s` in seconds.
pub const MAX_TIMEOUT_S: u64 = 3600;
/// Outputs longer than this many characters are middle-truncated.
pub const OUTPUT_MAX_CHARS: usize = 100_000;
/// Characters kept from each end when truncating.
const KEEP_CHARS: usize = OUTPUT_MAX_CHARS / 2;

/// Error raised before/while spawning a command. Rendered to the model as a tool result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellError(pub String);

impl std::fmt::Display for ShellError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ShellError {}

/// Shell family used to run commands.
///
/// Some variants are only constructed on their target platform.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellKind {
    /// Unix shell (`$SHELL`, default `bash`) invoked as `<shell> -c <command>`.
    Unix {
        /// Executable name or path.
        program: String,
        /// First line of `<shell> --version`.
        version: String,
    },
    /// PowerShell 7 (`pwsh`) on Windows.
    PowerShell7 {
        /// Version string reported by `pwsh --version`.
        version: String,
    },
    /// Windows PowerShell 5.1 (`powershell.exe`).
    PowerShell51 {
        /// Version string from `$PSVersionTable.PSVersion`.
        version: String,
    },
}

impl ShellKind {
    fn build_command(&self, command: &str) -> Command {
        match self {
            ShellKind::Unix { program, .. } => {
                let mut cmd = Command::new(program);
                cmd.arg("-c").arg(command);
                cmd
            }
            ShellKind::PowerShell7 { .. } => {
                let mut cmd = Command::new("pwsh");
                cmd.args([
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    command,
                ]);
                cmd
            }
            ShellKind::PowerShell51 { .. } => {
                // Windows PowerShell 5.1 encodes redirected output with the OEM code page
                // by default, and a syntax error aborts the script before any in-script
                // encoding setup runs. Pass the command through an environment variable
                // and evaluate it with Invoke-Expression only after UTF-8 is configured,
                // so even parse-error messages are readable UTF-8 on every locale.
                const PS51_WRAPPER: &str = "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; $OutputEncoding=[System.Text.Encoding]::UTF8; $gish_cmd=$env:GISH_SHELL_COMMAND; Remove-Item Env:GISH_SHELL_COMMAND -ErrorAction SilentlyContinue; $Error.Clear(); $global:LASTEXITCODE=0; Invoke-Expression $gish_cmd; if ($Error.Count -gt 0 -or $LASTEXITCODE -ne 0) { exit 1 }";
                let mut cmd = Command::new("powershell.exe");
                cmd.args([
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    PS51_WRAPPER,
                ]);
                cmd.env("GISH_SHELL_COMMAND", command);
                cmd
            }
        }
    }
}

static DETECTED: OnceLock<ShellKind> = OnceLock::new();

/// Return the process-wide detected shell (detected once on first call).
pub fn current() -> &'static ShellKind {
    DETECTED.get_or_init(detect)
}

/// Detect the shell for this platform.
///
/// Unix: `$SHELL` basename, falling back to `bash`.
/// Windows: `pwsh` on PATH, otherwise `powershell.exe`.
pub fn detect() -> ShellKind {
    #[cfg(windows)]
    {
        if find_in_path("pwsh").is_some() {
            return ShellKind::PowerShell7 {
                version: first_line(Command::new("pwsh").arg("--version")),
            };
        }
        let version = first_line(Command::new("powershell.exe").args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$PSVersionTable.PSVersion.ToString()",
        ]));
        ShellKind::PowerShell51 { version }
    }
    #[cfg(not(windows))]
    {
        let program = std::env::var("SHELL")
            .ok()
            .and_then(|s| {
                std::path::Path::new(&s)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_owned)
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "bash".into());
        let version = first_line(Command::new(&program).arg("--version"));
        ShellKind::Unix { program, version }
    }
}

fn first_line(cmd: &mut Command) -> String {
    cmd.stdin(Stdio::null()).stderr(Stdio::null());
    let Ok(output) = cmd.output() else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().next().unwrap_or("").trim().to_string()
}

#[cfg(windows)]
fn find_in_path(name: &str) -> Option<std::path::PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for candidate in [dir.join(format!("{name}.exe")), dir.join(name)] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Run one shell command and return its merged, possibly truncated output.
///
/// `timeout_s`: optional seconds (1..=3600 inclusive); `None` uses
/// [`DEFAULT_TIMEOUT_S`]. Out-of-range values are rejected before spawning.
/// A non-zero exit code is a normal outcome, not an error; only validation and
/// spawn failures return `Err`.
pub fn run(command: &str, timeout_s: Option<f64>) -> Result<ShellOutput, ShellError> {
    let timeout = resolve_timeout(timeout_s)?;
    let shell = current();
    let mut cmd = shell.build_command(command);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    let started = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| ShellError(format!("failed to spawn shell: {e}")))?;

    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    spawn_reader(child.stdout.take(), tx.clone());
    spawn_reader(child.stderr.take(), tx);

    let mut timed_out = false;
    let mut status = None;
    loop {
        match child.try_wait() {
            Ok(Some(s)) => {
                status = Some(s);
                break;
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    kill_tree(&mut child);
                    timed_out = true;
                    status = child.wait().ok();
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => break,
        }
    }

    let duration_s = started.elapsed().as_secs_f64();
    let mut bytes = Vec::new();
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(chunk) => bytes.extend_from_slice(&chunk),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // A background grandchild may still hold the pipe open; stop waiting.
                break;
            }
        }
    }

    let full = String::from_utf8_lossy(&bytes).into_owned();
    let (output, full_output_path) = truncate_output(&full);

    let exit_code = if timed_out {
        None
    } else {
        status.and_then(|s| s.code())
    };

    Ok(ShellOutput {
        exit_code,
        output,
        timed_out,
        duration_s,
        full_output_path,
    })
}

/// Validate/resolve the requested timeout in seconds.
pub fn resolve_timeout(timeout_s: Option<f64>) -> Result<Duration, ShellError> {
    match timeout_s {
        None => Ok(Duration::from_secs(DEFAULT_TIMEOUT_S)),
        Some(v) => {
            if !v.is_finite() || v < 1.0 || v > MAX_TIMEOUT_S as f64 {
                return Err(ShellError(format!(
                    "timeout_s must be between 1 and {MAX_TIMEOUT_S} seconds, got {}; command not run",
                    format_number(v)
                )));
            }
            Ok(Duration::from_secs_f64(v))
        }
    }
}

fn format_number(v: f64) -> String {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn spawn_reader(stream: Option<impl Read + Send + 'static>, tx: mpsc::Sender<Vec<u8>>) {
    let Some(mut stream) = stream else { return };
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });
}

fn kill_tree(child: &mut Child) {
    let pid = child.id();
    #[cfg(unix)]
    {
        // The child leads its own process group (see `process_group(0)` above).
        let _ = Command::new("kill")
            .args(["-KILL", &format!("-{pid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

/// Middle-truncate output over [`OUTPUT_MAX_CHARS`] characters, saving the full
/// text to a temp file. Returns the (possibly truncated) output and the temp path.
fn truncate_output(full: &str) -> (String, Option<std::path::PathBuf>) {
    if full.chars().count() <= OUTPUT_MAX_CHARS {
        return (full.to_string(), None);
    }
    let head: String = full.chars().take(KEEP_CHARS).collect();
    let tail: String = {
        let mut chars: Vec<char> = full.chars().rev().take(KEEP_CHARS).collect();
        chars.reverse();
        chars.into_iter().collect()
    };
    let output = format!("{head}\n[gish: output truncated, middle omitted]\n{tail}");

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!("gish-output-{}-{nanos}.txt", std::process::id()));
    let saved = std::fs::write(&path, full).is_ok();
    (output, saved.then_some(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path_suffix() -> String {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        format!("{}-{nanos}", std::process::id())
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("gish-shell-test-{}-{name}", path_suffix()))
    }

    #[cfg(windows)]
    fn cmd_noop() -> &'static str {
        "exit 0"
    }
    #[cfg(not(windows))]
    fn cmd_noop() -> &'static str {
        "true"
    }

    #[cfg(windows)]
    fn cmd_exit_1() -> &'static str {
        "exit 1"
    }
    #[cfg(not(windows))]
    fn cmd_exit_1() -> &'static str {
        "exit 1"
    }

    #[cfg(windows)]
    fn cmd_sleep_60() -> &'static str {
        "Start-Sleep -Seconds 60"
    }
    #[cfg(not(windows))]
    fn cmd_sleep_60() -> &'static str {
        "sleep 60"
    }

    #[cfg(windows)]
    fn cmd_big_stdout() -> &'static str {
        "Write-Output ('x' * 200000)"
    }
    #[cfg(not(windows))]
    fn cmd_big_stdout() -> &'static str {
        "head -c 200000 /dev/zero | tr '\\0' 'x'"
    }

    #[cfg(windows)]
    fn cmd_big_stderr() -> &'static str {
        "[Console]::Error.Write(('e' * 200000))"
    }
    #[cfg(not(windows))]
    fn cmd_big_stderr() -> &'static str {
        "yes err | head -c 200000 >&2; true"
    }

    #[cfg(windows)]
    fn cmd_missing() -> &'static str {
        "definitely_not_a_command_gish_test"
    }
    #[cfg(not(windows))]
    fn cmd_missing() -> &'static str {
        "definitely_not_a_command_gish_test"
    }

    #[cfg(windows)]
    fn cmd_touch(path: &std::path::Path) -> String {
        format!(
            "New-Item -ItemType File -Force '{}' | Out-Null",
            path.display()
        )
    }
    #[cfg(not(windows))]
    fn cmd_touch(path: &std::path::Path) -> String {
        format!("touch '{}'", path.display())
    }

    #[test]
    fn long_output_is_middle_truncated_and_saved() {
        let out = run(cmd_big_stdout(), None).unwrap();
        assert_eq!(out.exit_code, Some(0));
        assert!(out
            .output
            .contains("[gish: output truncated, middle omitted]"));
        assert!(out.output.starts_with("xxxx"));
        let body_chars = out.output.chars().filter(|c| *c == 'x').count();
        assert!(body_chars <= OUTPUT_MAX_CHARS, "kept {body_chars} x chars");
        let path = out.full_output_path.expect("full output file path");
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.len() >= 200_000);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn timeout_kills_command() {
        let started = Instant::now();
        let out = run(cmd_sleep_60(), Some(1.0)).unwrap();
        assert!(out.timed_out);
        assert_eq!(out.exit_code, None);
        assert!(started.elapsed() < Duration::from_secs(15));
        assert!(out.tool_content().contains("[killed after 1s timeout]"));
    }

    #[cfg(unix)]
    #[test]
    fn timeout_kills_child_process_tree() {
        let pid_file = temp_path("child-pid");
        let script_file = temp_path("child-script");
        let pid_str = pid_file.display().to_string();
        std::fs::write(
            &script_file,
            format!("sleep 60 &\necho $! > '{pid_str}'\nwait\n"),
        )
        .unwrap();
        let command = format!("sh '{}'", script_file.display());
        let out = run(&command, Some(1.0)).unwrap();
        assert!(out.timed_out);
        let child_pid = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .to_string();
        // Give the kernel a moment to reap the killed process group.
        std::thread::sleep(Duration::from_millis(200));
        let alive = Command::new("kill")
            .args(["-0", &child_pid])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        assert!(!alive, "grandchild {child_pid} survived timeout");
        let _ = std::fs::remove_file(pid_file);
        let _ = std::fs::remove_file(script_file);
    }

    #[test]
    fn nonzero_exit_is_normal_output() {
        let out = run(cmd_exit_1(), None).unwrap();
        assert_eq!(out.exit_code, Some(1));
        assert!(!out.timed_out);
        assert!(out.tool_content().contains("[exit 1,"));
    }

    #[test]
    fn no_output_command() {
        let out = run(cmd_noop(), None).unwrap();
        assert_eq!(out.exit_code, Some(0));
        assert!(out.output.trim().is_empty());
    }

    #[test]
    fn large_stderr_is_merged_and_truncated() {
        let out = run(cmd_big_stderr(), None).unwrap();
        assert_eq!(out.exit_code, Some(0));
        assert!(out
            .output
            .contains("[gish: output truncated, middle omitted]"));
        assert!(out.output.contains('e'));
        if let Some(path) = out.full_output_path {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn missing_command_reports_shell_error() {
        let out = run(cmd_missing(), None).unwrap();
        assert_ne!(out.exit_code, Some(0));
        assert!(!out.output.trim().is_empty());
        #[cfg(not(windows))]
        assert_eq!(out.exit_code, Some(127));
    }

    #[test]
    fn out_of_range_timeout_is_rejected_without_running() {
        for value in [0.0, 9999.0] {
            let marker = temp_path("never-created");
            let err = run(&cmd_touch(&marker), Some(value)).unwrap_err();
            let expected = format!(
                "timeout_s must be between 1 and 3600 seconds, got {}; command not run",
                format_number(value)
            );
            assert_eq!(err.0, expected);
            assert!(!marker.exists(), "command ran despite invalid timeout");
        }
    }

    #[test]
    fn utf8_output_roundtrip() {
        #[cfg(windows)]
        let command = "Write-Output '中文测试'";
        #[cfg(not(windows))]
        let command = "printf '中文测试'";
        let out = run(command, None).unwrap();
        assert_eq!(out.exit_code, Some(0));
        assert!(
            out.output.contains("中文测试"),
            "output was {:?}",
            out.output
        );
    }

    #[cfg(windows)]
    #[test]
    fn powershell_parse_errors_are_utf8() {
        let out = run("this_is_not || a_valid_command", None).unwrap();
        assert_ne!(out.exit_code, Some(0));
        assert!(!out.output.trim().is_empty(), "expected parse error output");
        assert!(
            !out.output.contains('\u{fffd}'),
            "output was {:?}",
            out.output
        );
    }

    #[test]
    fn detection_reports_a_shell() {
        match detect() {
            ShellKind::Unix { program, .. } => assert!(!program.is_empty()),
            ShellKind::PowerShell7 { .. } => {}
            ShellKind::PowerShell51 { .. } => {}
        }
    }
}
