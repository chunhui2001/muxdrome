//! stderr logger.
//!
//! `{time} {level} {module}::{file}:{line} {message}`

use std::io::Write;

use env_logger::Env;

pub fn init() {
    env_logger::Builder::from_env(Env::default().default_filter_or("info"))
        .format(|buf, record| {
            writeln!(
                buf,
                "{} {:<5} {}::{}:{} {}",
                buf.timestamp_millis(),
                record.level(),
                record.module_path().unwrap_or("-"),
                record.file().unwrap_or("-"),
                record.line().unwrap_or(0),
                record.args()
            )
        })
        .init();
}
