//! Terminal output: colour only when a person is reading (a TTY, and
//! `NO_COLOR` unset), so pipes and scripts get plain text.

use std::io::IsTerminal;

pub const GREEN: &str = "32";
pub const RED: &str = "31";
pub const DIM: &str = "2";

fn colour(stderr: bool) -> bool {
    let tty = if stderr { std::io::stderr().is_terminal() } else { std::io::stdout().is_terminal() };
    tty && std::env::var_os("NO_COLOR").is_none()
}

/// Style text for stdout.
pub fn paint(code: &str, s: &str) -> String {
    style(code, s, colour(false))
}

/// Style text for stderr.
pub fn paint_err(code: &str, s: &str) -> String {
    style(code, s, colour(true))
}

fn style(code: &str, s: &str, on: bool) -> String {
    if code.is_empty() || !on { s.to_string() } else { format!("\x1b[{code}m{s}\x1b[0m") }
}

/// "Working…" line on stderr, only for people at a terminal.
pub fn progress(msg: &str) {
    if std::io::stderr().is_terminal() {
        eprintln!("{}", paint_err(DIM, msg));
    }
}

/// A dim follow-up hint on stdout (e.g. what to try next).
pub fn hint(msg: &str) {
    println!("{}", paint(DIM, msg));
}

/// Pad to a display width (names can hold non-ASCII characters).
pub fn pad(s: &str, width: usize) -> String {
    format!("{s}{}", " ".repeat(width.saturating_sub(s.chars().count())))
}
