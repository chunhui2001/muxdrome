//! stderr logger.
//!
//! `{time} {level} {module}::{file}:{line} {message}`
//! WARN lines use the yellow warning theme when stderr is a terminal.

use std::io::{IsTerminal, Write};

use env_logger::Env;
use log::Level;

const YELLOW: &str = "\x1b[33m";
const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";

pub fn init() {
    env_logger::Builder::from_env(Env::default().default_filter_or("info"))
        .format(|buf, record| {
            let prefix = format!(
                "{} {:<5} {}::{}:{}",
                buf.timestamp_millis(),
                record.level(),
                record.module_path().unwrap_or("-"),
                record.file().unwrap_or("-"),
                record.line().unwrap_or(0),
            );
            if record.level() == Level::Warn && std::io::stderr().is_terminal() {
                writeln!(buf, "{YELLOW}{prefix} {BOLD}{}{RESET}", record.args())
            } else {
                writeln!(buf, "{prefix} {}", record.args())
            }
        })
        .init();
}
