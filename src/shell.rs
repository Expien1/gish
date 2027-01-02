//! Shell resolution and command execution.
//!
//! Independent of HTTP/JSON/CLI so it can be tested in isolation. A shell is
//! resolved once to an absolute executable path plus a family that determines
//! how commands are invoked. Every command runs in a fresh process with stdin
//! from the null device, stdout and stderr merged, killed as a process tree on
//! timeout, and middle-truncated when huge.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Default per-command timeout in seconds.
pub const DEFAULT_TIMEOUT_S: u64 = 600;
/// Hard upper bound for `timeout_s` in seconds.
pub const MAX_TIMEOUT_S: u64 = 3600;
/// Error raised before/while resolving or spawning a shell. Rendered to the
/// model as a tool result (or reported as a config error for bad `shell` values).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellError(pub String);

impl std::fmt::Display for ShellError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ShellError {}

/// Shell family determining how a command is passed to the executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellFamily {
    /// POSIX-style shell (bash/zsh/sh/dash/ksh/fish/ash) invoked with `-c`.
    Posix,
    /// Windows PowerShell 5.1 (`powershell.exe`) with UTF-8 wrapper.
    PowerShell51,
    /// PowerShell 7 (`pwsh`) invoked with `-Command`.
    PowerShell7,
    /// Windows `cmd.exe` invoked with `/D /C`.
    Cmd,
}

/// Resolved shell executable and family.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellKind {
    /// Absolute path to the shell executable.
    pub path: PathBuf,
    /// Family used to choose invocation arguments.
    pub family: ShellFamily,
}

impl ShellKind {
    /// Short, stable label for the model and diagnostics, e.g. `bash` or
    /// `Windows PowerShell 5.1`.
    pub fn display_name(&self) -> String {
        match self.family {
            ShellFamily::Posix => self
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_string)
                .unwrap_or_else(|| "shell".into()),
            ShellFamily::PowerShell51 => "Windows PowerShell 5.1".into(),
            ShellFamily::PowerShell7 => "PowerShell 7".into(),
            ShellFamily::Cmd => "cmd.exe".into(),
        }
    }

    /// Minimal, stable text embedded in the shell tool description so the model
    /// knows which executable and shell family will run its commands.
    pub fn model_description(&self) -> String {
        format!(
            "Current shell: {} ({}).",
            self.path.display(),
            self.display_name()
        )
    }

    fn build_command(&self, command: &str) -> Command {
        match self.family {
            ShellFamily::Posix => {
                let mut cmd = Command::new(&self.path);
                cmd.arg("-c").arg(command);
                cmd
            }
            ShellFamily::PowerShell7 => {
                let mut cmd = Command::new(&self.path);
                cmd.args([
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    command,
                ]);
                cmd
            }
            ShellFamily::PowerShell51 => {
                // Windows PowerShell 5.1 encodes redirected output with the OEM code page
                // by default, and a syntax error aborts the script before any in-script
                // encoding setup runs. Pass the command through an environment variable
                // and evaluate it with Invoke-Expression only after UTF-8 is configured,
                // so even parse-error messages are readable UTF-8 on every locale.
                const PS51_WRAPPER: &str = "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; $OutputEncoding=[System.Text.Encoding]::UTF8; $gish_cmd=$env:GISH_SHELL_COMMAND; Remove-Item Env:GISH_SHELL_COMMAND -ErrorAction SilentlyContinue; $Error.Clear(); $global:LASTEXITCODE=0; Invoke-Expression $gish_cmd; if ($Error.Count -gt 0 -or $LASTEXITCODE -ne 0) { exit 1 }";
                let mut cmd = Command::new(&self.path);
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
            ShellFamily::Cmd => {
                let mut cmd = Command::new(&self.path);
                cmd.args(["/D", "/C", command]);
                cmd
            }
        }
    }
}

/// Resolve the shell to use.
///
/// `configured`: path or executable name from `[runtime] shell`; when `None`/empty
/// auto-detects (`$SHELL` then `bash` on Unix; `pwsh` then `powershell` on
/// Windows). The returned path is absolute.
pub fn resolve(configured: Option<&str>) -> Result<ShellKind, ShellError> {
    if let Some(spec) = configured.map(str::trim).filter(|s| !s.is_empty()) {
        let path = resolve_executable(spec)?;
        let family = classify(&path)?;
        return Ok(ShellKind { path, family });
    }
    auto_detect()
}

fn auto_detect() -> Result<ShellKind, ShellError> {
    #[cfg(windows)]
    {
        for name in ["pwsh", "powershell"] {
            if let Ok(path) = resolve_executable(name) {
                let family = classify(&path)?;
                return Ok(ShellKind { path, family });
            }
        }
        if let Some(root) = std::env::var_os("SystemRoot") {
            let fallback =
                PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
            if fallback.is_file() {
                return Ok(ShellKind {
                    path: fallback,
                    family: ShellFamily::PowerShell51,
                });
            }
        }
        Err(ShellError(
            "no supported shell found (looked for pwsh, powershell in PATH)".into(),
        ))
    }
    #[cfg(not(windows))]
    {
        if let Ok(shell) = std::env::var("SHELL")
            && !shell.trim().is_empty()
            && let Ok(path) = resolve_executable(shell.trim())
            && let Ok(family) = classify(&path)
        {
            return Ok(ShellKind { path, family });
        }
        let path = resolve_executable("bash").map_err(|_| {
            ShellError(
                "no supported shell found ($SHELL unset/invalid and bash not in PATH)".into(),
            )
        })?;
        let family = classify(&path)?;
        Ok(ShellKind { path, family })
    }
}

fn classify(path: &Path) -> Result<ShellFamily, ShellError> {
    let base = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let name = base.strip_suffix(".exe").unwrap_or(&base);
    match name {
        "bash" | "zsh" | "sh" | "dash" | "ksh" | "fish" | "ash" => Ok(ShellFamily::Posix),
        "powershell" => Ok(ShellFamily::PowerShell51),
        "pwsh" => Ok(ShellFamily::PowerShell7),
        "cmd" => Ok(ShellFamily::Cmd),
        other => Err(ShellError(format!(
            "unsupported shell `{other}` (supported: bash, zsh, sh, dash, ksh, fish, ash, pwsh, powershell, cmd)"
        ))),
    }
}

fn resolve_executable(spec: &str) -> Result<PathBuf, ShellError> {
    let has_separator = spec.contains('/') || (cfg!(windows) && spec.contains('\\'));
    if has_separator || Path::new(spec).is_absolute() {
        let candidate = absolute(Path::new(spec))?;
        if candidate.is_file() {
            return Ok(candidate);
        }
        #[cfg(windows)]
        if candidate.extension().is_none() {
            let with_exe = candidate.with_extension("exe");
            if with_exe.is_file() {
                return Ok(with_exe);
            }
        }
        return Err(ShellError(format!("shell not found: {spec}")));
    }

    let path_var = std::env::var_os("PATH")
        .ok_or_else(|| ShellError(format!("cannot resolve shell `{spec}`: PATH is not set")))?;
    for dir in std::env::split_paths(&path_var) {
        #[cfg(windows)]
        let candidates = {
            let mut v = vec![dir.join(spec)];
            if Path::new(spec).extension().is_none() {
                v.push(dir.join(format!("{spec}.exe")));
            }
            v
        };
        #[cfg(not(windows))]
        let candidates = vec![dir.join(spec)];
        for candidate in candidates {
            if candidate.is_file() {
                return absolute(&candidate);
            }
        }
    }
    Err(ShellError(format!("shell not found in PATH: {spec}")))
}

fn absolute(path: &Path) -> Result<PathBuf, ShellError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        let cwd =
            std::env::current_dir().map_err(|e| ShellError(format!("cannot read cwd: {e}")))?;
        Ok(cwd.join(path))
    }
}

/// Run one shell command and return its merged, possibly truncated output.
///
/// `timeout_s`: optional seconds (1..=3600 inclusive); `None` uses
/// [`DEFAULT_TIMEOUT_S`]. Out-of-range values are rejected before spawning.
/// `max_output_chars`: keep at most this many characters from the output
/// (middle-truncated, equal halves); `0` disables truncation.
/// A non-zero exit code is a normal outcome, not an error; only validation and
/// spawn failures return `Err`.
pub fn run(
    shell: &ShellKind,
    command: &str,
    timeout_s: Option<f64>,
    max_output_chars: usize,
) -> Result<ShellOutput, ShellError> {
    let timeout = resolve_timeout(timeout_s)?;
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
    let (output, full_output_path) = truncate_output(&full, max_output_chars);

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

/// Middle-truncate output over `max_chars` characters, saving the full text to
/// a temp file. `max_chars == 0` disables truncation. Returns the (possibly
/// truncated) output and the temp path.
fn truncate_output(full: &str, max_chars: usize) -> (String, Option<PathBuf>) {
    if max_chars == 0 || full.chars().count() <= max_chars {
        return (full.to_string(), None);
    }
    let head_len = max_chars / 2;
    let tail_len = max_chars - head_len;
    let head: String = full.chars().take(head_len).collect();
    let tail: String = {
        let mut chars: Vec<char> = full.chars().rev().take(tail_len).collect();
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

/// Result of running one shell command.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellOutput {
    /// Process exit code; `None` when the command timed out before exiting.
    pub exit_code: Option<i32>,
    /// Merged stdout+stderr, middle-truncated when larger than the configured limit.
    pub output: String,
    /// Whether the command was killed by the timeout.
    pub timed_out: bool,
    /// Wall-clock execution time in seconds.
    pub duration_s: f64,
    /// Path to the full, untruncated output if truncation occurred.
    pub full_output_path: Option<PathBuf>,
}

impl ShellOutput {
    /// Render this result as the text content of a `role: "tool"` message.
    pub fn tool_content(&self) -> String {
        let mut content = self.output.clone();
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        if let Some(path) = &self.full_output_path {
            content.push_str(&format!("[full output: {}]\n", path.display()));
        }
        if self.timed_out {
            content.push_str(&format!(
                "[timeout: killed after {}s]",
                self.duration_s.round() as u64
            ));
        } else {
            let exit = match self.exit_code {
                Some(code) => code.to_string(),
                None => "none".into(),
            };
            content.push_str(&format!("[exit: {}, {:.1}s]", exit, self.duration_s));
        }
        content
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT_LIMIT: usize = 20_000;

    fn test_shell() -> ShellKind {
        resolve(None).unwrap()
    }

    fn path_suffix() -> String {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        format!("{}-{nanos}", std::process::id())
    }

    fn temp_path(name: &str) -> PathBuf {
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

    fn cmd_missing() -> &'static str {
        "definitely_not_a_command_gish_test"
    }

    #[cfg(windows)]
    fn cmd_touch(path: &Path) -> String {
        format!(
            "New-Item -ItemType File -Force '{}' | Out-Null",
            path.display()
        )
    }
    #[cfg(not(windows))]
    fn cmd_touch(path: &Path) -> String {
        format!("touch '{}'", path.display())
    }

    #[test]
    fn long_output_is_middle_truncated_and_saved() {
        let out = run(&test_shell(), cmd_big_stdout(), None, DEFAULT_LIMIT).unwrap();
        assert_eq!(out.exit_code, Some(0));
        assert!(
            out.output
                .contains("[gish: output truncated, middle omitted]")
        );
        assert!(out.output.starts_with("xxxx"));
        let body_chars = out.output.chars().filter(|c| *c == 'x').count();
        assert!(body_chars <= DEFAULT_LIMIT, "kept {body_chars} x chars");
        let path = out.full_output_path.expect("full output file path");
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.len() >= 200_000);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn small_configured_limit_truncates_with_equal_halves() {
        let out = run(&test_shell(), cmd_big_stdout(), None, 100).unwrap();
        assert!(
            out.output
                .contains("[gish: output truncated, middle omitted]")
        );
        let marker = "\n[gish: output truncated, middle omitted]\n";
        assert_eq!(out.output.chars().count(), 100 + marker.chars().count());
        assert!(out.output.starts_with(&"x".repeat(50)));
        assert!(out.full_output_path.is_some());
    }

    #[test]
    fn zero_limit_disables_truncation() {
        let out = run(&test_shell(), cmd_big_stdout(), None, 0).unwrap();
        assert!(out.output.chars().count() >= 200_000);
        assert!(out.output.contains(&"x".repeat(200_000)));
        assert!(!out.output.contains("[gish: output truncated"));
        assert!(out.full_output_path.is_none());
    }

    #[test]
    fn timeout_kills_command() {
        let started = Instant::now();
        let out = run(&test_shell(), cmd_sleep_60(), Some(1.0), DEFAULT_LIMIT).unwrap();
        assert!(out.timed_out);
        assert_eq!(out.exit_code, None);
        assert!(started.elapsed() < Duration::from_secs(15));
        let content = out.tool_content();
        assert!(content.contains("[timeout: killed after 1s]"));
        assert!(!content.contains("exit_code:"));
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
        let out = run(&test_shell(), &command, Some(1.0), DEFAULT_LIMIT).unwrap();
        assert!(out.timed_out);
        let child_pid = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .to_string();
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
        let out = run(&test_shell(), cmd_exit_1(), None, DEFAULT_LIMIT).unwrap();
        assert_eq!(out.exit_code, Some(1));
        assert!(!out.timed_out);
        assert!(out.tool_content().ends_with("]"));
        assert!(out.tool_content().contains("[exit: 1,"));
        assert!(!out.tool_content().contains("stdout:"));
    }

    #[test]
    fn no_output_command() {
        let out = run(&test_shell(), cmd_noop(), None, DEFAULT_LIMIT).unwrap();
        assert_eq!(out.exit_code, Some(0));
        assert!(out.output.trim().is_empty());
        assert!(out.tool_content().starts_with("[exit: 0, "));
    }

    #[test]
    fn large_stderr_is_merged_and_truncated() {
        let out = run(&test_shell(), cmd_big_stderr(), None, DEFAULT_LIMIT).unwrap();
        assert_eq!(out.exit_code, Some(0));
        assert!(
            out.output
                .contains("[gish: output truncated, middle omitted]")
        );
        assert!(out.output.contains('e'));
        if let Some(path) = out.full_output_path {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn missing_command_reports_shell_error() {
        let out = run(&test_shell(), cmd_missing(), None, DEFAULT_LIMIT).unwrap();
        assert_ne!(out.exit_code, Some(0));
        assert!(!out.output.trim().is_empty());
        #[cfg(not(windows))]
        assert_eq!(out.exit_code, Some(127));
    }

    #[test]
    fn out_of_range_timeout_is_rejected_without_running() {
        let shell = test_shell();
        for value in [0.0, 9999.0] {
            let marker = temp_path("never-created");
            let err = run(&shell, &cmd_touch(&marker), Some(value), DEFAULT_LIMIT).unwrap_err();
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
        let out = run(&test_shell(), command, None, DEFAULT_LIMIT).unwrap();
        assert_eq!(out.exit_code, Some(0));
        assert!(
            out.output.contains("中文测试"),
            "output was {:?}",
            out.output
        );
    }

    #[cfg(windows)]
    #[test]
    fn powershell51_parse_errors_are_utf8() {
        let shell = test_shell();
        if shell.family != ShellFamily::PowerShell51 {
            return;
        }
        let out = run(
            &shell,
            "this_is_not || a_valid_command",
            None,
            DEFAULT_LIMIT,
        )
        .unwrap();
        assert_ne!(out.exit_code, Some(0));
        assert!(!out.output.trim().is_empty(), "expected parse error output");
        assert!(
            !out.output.contains('\u{fffd}'),
            "output was {:?}",
            out.output
        );
    }

    #[test]
    fn resolve_returns_absolute_supported_shell() {
        let shell = resolve(None).unwrap();
        assert!(shell.path.is_absolute());
        assert!(shell.path.is_file());
        let desc = shell.model_description();
        assert!(desc.contains(&shell.path.display().to_string()));
        assert!(desc.starts_with("Current shell: "));
    }

    #[test]
    fn resolve_accepts_name_path_and_rejects_unknown_or_missing() {
        #[cfg(windows)]
        let name = "powershell";
        #[cfg(not(windows))]
        let name = "sh";
        let by_name = resolve(Some(name)).unwrap();
        assert!(by_name.path.is_absolute());
        let by_path = resolve(Some(&by_name.path.to_string_lossy())).unwrap();
        assert_eq!(by_path.path, by_name.path);

        let err = resolve(Some("definitely_missing_shell_xyz")).unwrap_err();
        assert!(err.0.contains("shell not found"), "{}", err.0);

        let unknown = {
            let base = temp_path("nushell");
            if cfg!(windows) {
                base.with_extension("exe")
            } else {
                base
            }
        };
        std::fs::write(&unknown, "").unwrap();
        let err = resolve(Some(&unknown.to_string_lossy())).unwrap_err();
        assert!(err.0.contains("unsupported shell"), "{}", err.0);
        let _ = std::fs::remove_file(&unknown);
    }
}
