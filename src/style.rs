//! Minimal ANSI styling for terminal output.
//!
//! No external dependencies: colors are emitted only when enabled for the
//! target stream. `auto` enables colors per stream when it is a terminal,
//! `NO_COLOR` is unset/empty, and `TERM` is not `dumb`.

use std::io::IsTerminal;
use std::str::FromStr;

/// ANSI reset sequence.
pub const RESET: &str = "\x1b[0m";
/// Dim text (used for reasoning).
pub const DIM: &str = "\x1b[2m";
/// Bold cyan (used for tool commands).
pub const BOLD_CYAN: &str = "\x1b[1;36m";
/// Bold red (used for errors).
pub const BOLD_RED: &str = "\x1b[1;31m";
/// Yellow (used for warnings and context repair notices).
pub const YELLOW: &str = "\x1b[33m";

/// When to emit ANSI color sequences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorChoice {
    /// Color only on terminals that support/expect color (default).
    #[default]
    Auto,
    /// Always emit ANSI color sequences (never colors JSON stdout).
    Always,
    /// Never emit ANSI color sequences.
    Never,
}

impl FromStr for ColorChoice {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "auto" => Ok(ColorChoice::Auto),
            "always" => Ok(ColorChoice::Always),
            "never" => Ok(ColorChoice::Never),
            other => Err(format!(
                "invalid color mode `{other}` (expected `auto`, `always`, or `never`)"
            )),
        }
    }
}

/// Per-stream color decision, computed once at startup.
#[derive(Debug, Clone, Copy)]
pub struct Styler {
    stdout: bool,
    stderr: bool,
}

impl Styler {
    /// Resolve styling for stdout/stderr from `choice` and the process env.
    pub fn new(choice: ColorChoice) -> Self {
        let stdout_tty = std::io::stdout().is_terminal();
        let stderr_tty = std::io::stderr().is_terminal();
        let env = ColorEnv::from_process();
        let stdout = decide(choice, stdout_tty, &env);
        let stderr = decide(choice, stderr_tty, &env);
        #[cfg(windows)]
        {
            if stdout {
                enable_windows_vt(StdHandle::Output);
            }
            if stderr {
                enable_windows_vt(StdHandle::Error);
            }
        }
        Self { stdout, stderr }
    }

    /// Wrap text with `code` when stdout coloring is enabled.
    pub fn paint_stdout(&self, code: &str, text: &str) -> String {
        paint(self.stdout, code, text)
    }

    /// Wrap text with `code` when stderr coloring is enabled.
    pub fn paint_stderr(&self, code: &str, text: &str) -> String {
        paint(self.stderr, code, text)
    }
}

/// Wrap text with ANSI `code` + reset when enabled and text is non-empty.
pub fn paint(enabled: bool, code: &str, text: &str) -> String {
    if enabled && !text.is_empty() {
        format!("{code}{text}{RESET}")
    } else {
        text.to_string()
    }
}

struct ColorEnv {
    no_color: bool,
    term_dumb: bool,
}

impl ColorEnv {
    fn from_process() -> Self {
        Self {
            no_color: std::env::var_os("NO_COLOR")
                .map(|v| !v.is_empty())
                .unwrap_or(false),
            term_dumb: std::env::var("TERM").map(|t| t == "dumb").unwrap_or(false),
        }
    }
}

fn decide(choice: ColorChoice, is_tty: bool, env: &ColorEnv) -> bool {
    match choice {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => is_tty && !env.no_color && !env.term_dumb,
    }
}

#[cfg(windows)]
#[derive(Clone, Copy)]
enum StdHandle {
    Output,
    Error,
}

#[cfg(windows)]
fn enable_windows_vt(which: StdHandle) {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> Handle;
        fn GetConsoleMode(h_console_handle: Handle, lp_mode: *mut u32) -> i32;
        fn SetConsoleMode(h_console_handle: Handle, dw_mode: u32) -> i32;
    }

    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;

    let handle_id = match which {
        StdHandle::Output => STD_OUTPUT_HANDLE,
        StdHandle::Error => STD_ERROR_HANDLE,
    };
    // SAFETY: plain Win32 console calls with a valid standard-handle id and
    // stack-allocated mode buffer; failures (e.g. non-console streams) are
    // ignored.
    unsafe {
        let handle = GetStdHandle(handle_id);
        let mut mode: u32 = 0;
        if GetConsoleMode(handle, &mut mode) != 0 {
            let _ = SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(no_color: bool, term_dumb: bool) -> ColorEnv {
        ColorEnv {
            no_color,
            term_dumb,
        }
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
    fn auto_depends_on_tty_and_env() {
        let clean = env(false, false);
        assert!(decide(ColorChoice::Auto, true, &clean));
        assert!(!decide(ColorChoice::Auto, false, &clean));
        assert!(!decide(ColorChoice::Auto, true, &env(true, false)));
        assert!(!decide(ColorChoice::Auto, true, &env(false, true)));
        assert!(decide(ColorChoice::Always, false, &env(true, true)));
        assert!(!decide(ColorChoice::Never, true, &clean));
    }

    #[test]
    fn paint_wraps_only_when_enabled_and_non_empty() {
        assert_eq!(paint(true, DIM, "x"), format!("{DIM}x{RESET}"));
        assert_eq!(paint(false, DIM, "x"), "x");
        assert_eq!(paint(true, DIM, ""), "");
    }
}
