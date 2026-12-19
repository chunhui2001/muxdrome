//! ANSI highlighting for field values in user-facing log lines.

use std::fmt::Display;
use std::io::IsTerminal;

const GREEN: &str = "\x1b[32m";
const RESET: &str = "\x1b[0m";

/// Green `value` when stderr is a terminal; plain text when logs are redirected.
pub(crate) fn green(value: impl Display) -> String {
    if std::io::stderr().is_terminal() {
        format!("{GREEN}{value}{RESET}")
    } else {
        value.to_string()
    }
}
