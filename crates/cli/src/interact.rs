//! Terminal implementation of [`muxdrome_core::Interact`].
//!
//! Password / 2FA / max-certs prompts stay here; core only calls the trait.

use std::io::{self, IsTerminal, Write};
use std::path::Path;

use anyhow::{anyhow, bail, Result};
use dialoguer::console::style;
use dialoguer::theme::Theme;
use dialoguer::Select;
use muxdrome_core::{
    DevelopmentCertificate, Interact, Report, TwoFactorCallbackParams, TwoFactorCallbackResponse,
};

pub struct Terminal;

/// dialoguer's plain theme with the highlighted row in bold.
struct BoldActive;

impl Theme for BoldActive {
    fn format_select_prompt_item(
        &self,
        f: &mut dyn std::fmt::Write,
        text: &str,
        active: bool,
    ) -> std::fmt::Result {
        if active {
            write!(f, "> {}", style(text).bold())
        } else {
            write!(f, "  {text}")
        }
    }
}

/// Arrow-key menus need both a readable stdin and a visible stderr.
fn interactive() -> bool {
    io::stdin().is_terminal() && io::stderr().is_terminal()
}

fn account_labels(current: Option<&str>, accounts: &[String]) -> Vec<String> {
    accounts
        .iter()
        .map(|email| {
            if current == Some(email.as_str()) {
                format!("{email} (current)")
            } else {
                email.clone()
            }
        })
        .collect()
}

fn default_account_index(current: Option<&str>, accounts: &[String]) -> usize {
    current
        .and_then(|email| accounts.iter().position(|item| item == email))
        .unwrap_or(0)
}

/// Esc / q cancels the command rather than silently picking an account.
fn select_account(options: &[String], default: usize) -> Result<usize> {
    Select::with_theme(&BoldActive)
        .with_prompt("Choose Apple ID (↑/↓ to move, Enter to select, Esc to cancel)")
        .items(options)
        .default(default)
        .interact_opt()
        .map_err(|err| anyhow!("failed to read selection: {err}"))?
        .ok_or_else(|| anyhow!("Apple ID selection cancelled"))
}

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

    fn choose_connect_account(&self, current: Option<&str>, accounts: &[String]) -> Result<String> {
        if !interactive() || accounts.is_empty() {
            return muxdrome_core::text_choose_connect_account(self, current, accounts);
        }
        let mut options = account_labels(current, accounts);
        let new_index = options.len();
        options.push("Enter a new email…".to_string());

        let chosen = select_account(&options, default_account_index(current, accounts))?;
        if chosen == new_index {
            let entered = self.ask("Apple ID email: ")?;
            if entered.is_empty() {
                bail!("Apple ID email is empty");
            }
            return Ok(entered);
        }
        Ok(accounts[chosen].clone())
    }

    fn choose_existing_account(
        &self,
        current: Option<&str>,
        accounts: &[String],
    ) -> Result<String> {
        if !interactive() || accounts.is_empty() {
            return muxdrome_core::text_choose_existing_account(self, current, accounts);
        }
        let options = account_labels(current, accounts);
        let chosen = select_account(&options, default_account_index(current, accounts))?;
        Ok(accounts[chosen].clone())
    }

    fn select_certs_to_revoke(&self, items: &[String]) -> Result<Vec<usize>> {
        if !interactive() {
            let selection = self.ask(
                "Certificate numbers to revoke (comma-separated, e.g. 1,2, or 'all'; Enter to cancel): ",
            )?;
            return muxdrome_core::parse_revoke_selection(&selection, items.len());
        }

        let mut options: Vec<String> = items.to_vec();
        let all_index = if items.len() > 1 {
            options.push(format!("All {} certificates", items.len()));
            Some(options.len() - 1)
        } else {
            None
        };
        let cancel_index = options.len();
        options.push("Cancel".to_string());

        let chosen = Select::with_theme(&BoldActive)
            .with_prompt(
                "Select certificate to revoke (↑/↓ to move, Enter to select, Esc to cancel)",
            )
            .items(&options)
            .default(cancel_index)
            .interact_opt()
            .map_err(|err| anyhow!("failed to read selection: {err}"))?;

        match chosen {
            None => Ok(Vec::new()),
            Some(idx) if idx == cancel_index => Ok(Vec::new()),
            Some(idx) if all_index == Some(idx) => Ok((0..items.len()).collect()),
            Some(idx) => Ok(vec![idx]),
        }
    }

    fn warn_install_skipped(&self, reason: &str, kept: &Path) {
        const RESET: &str = "\x1b[0m";
        const BOLD: &str = "\x1b[1m";
        const YELLOW: &str = "\x1b[33m";
        eprintln!("{YELLOW}{BOLD}⚠ {reason}{RESET}");
        eprintln!("{YELLOW}⚠ signed app kept at {}{RESET}", kept.display());
        eprintln!(
            "{YELLOW}⚠ fix the USB install target and run install again, or use the signed app{RESET}"
        );
    }
}
