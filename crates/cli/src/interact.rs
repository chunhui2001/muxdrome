//! Terminal implementation of [`muxdrome_core::Interact`].
//!
//! Password / 2FA / max-certs prompts stay here; core only calls the trait.

use std::io::{self, Write};
use std::path::Path;

use anyhow::{anyhow, bail, Result};
use muxdrome_core::{
    DevelopmentCertificate, Interact, Report, TwoFactorCallbackParams, TwoFactorCallbackResponse,
};

pub struct Terminal;

impl Interact for Terminal {
    fn say(&self, line: &str) {
        eprintln!("{line}");
    }

    fn ask(&self, prompt: &str) -> Result<String> {
        eprint!("{prompt}");
        let _ = io::stderr().flush();
        let mut line = String::new();
        io::stdin()
            .read_line(&mut line)
            .map_err(|err| anyhow!("failed to read input: {err}"))?;
        Ok(line.trim().to_string())
    }

    fn prompt_password(&self, email: &str) -> Result<String> {
        eprintln!("Apple ID: {email}");
        let password = rpassword::prompt_password("Apple ID password: ")
            .map_err(|err| anyhow!("failed to read password: {err}"))?;
        if password.is_empty() {
            bail!("Apple ID account connect cancelled: empty password");
        }
        Ok(password)
    }

    fn two_factor(
        &self,
        params: TwoFactorCallbackParams,
    ) -> Result<TwoFactorCallbackResponse, Report> {
        muxdrome_core::two_factor_prompt(self, params)
    }

    fn max_certs(&self, certs: Vec<DevelopmentCertificate>) -> Result<Option<Vec<String>>, Report> {
        muxdrome_core::max_certs_prompt(self, certs)
    }

    fn warn_install_skipped(&self, reason: &str, kept: &Path) {
        const RESET: &str = "\x1b[0m";
        const BOLD: &str = "\x1b[1m";
        const YELLOW: &str = "\x1b[33m";
        eprintln!("{YELLOW}{BOLD}⚠ {reason}{RESET}");
        eprintln!("{YELLOW}⚠ signed app kept at {}{RESET}", kept.display());
        eprintln!(
            "{YELLOW}⚠ connect exactly one USB device and run install again, or use the signed app{RESET}"
        );
    }
}
