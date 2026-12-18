//! Injectable user interaction for connect / sign / install.
//!
//! CLI implements this with stdin, hidden password input, and stderr prompts.
//! GUI implements the same trait with dialogs / panels. Core never reads stdin.

use std::path::Path;

use anyhow::{bail, Result};
use isideload::auth::apple_account::{TwoFactorCallbackParams, TwoFactorCallbackResponse};
use isideload::dev::certificates::DevelopmentCertificate;
use rootcause::Report;

/// Target chosen by [`Interact::choose_logout_account`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogoutChoice {
    One(String),
    All,
}

/// Front-end callbacks. Methods take `&self` so isideload can hold the value
/// across `Send + Sync` login / max-certs futures.
pub trait Interact: Send + Sync {
    /// One line of user-facing prompt text (CLI: stderr, no extra logging).
    fn say(&self, line: &str);

    /// Write `prompt` then read one trimmed line.
    fn ask(&self, prompt: &str) -> Result<String>;

    /// Hidden Apple ID password. Empty input cancels connect.
    fn prompt_password(&self, email: &str) -> Result<String>;

    /// 2FA code or a resend / SMS / devices command.
    fn two_factor(
        &self,
        params: TwoFactorCallbackParams,
    ) -> Result<TwoFactorCallbackResponse, Report>;

    /// When the development-cert limit is hit: `None` means refuse revoke.
    fn max_certs(&self, certs: Vec<DevelopmentCertificate>) -> Result<Option<Vec<String>>, Report>;

    /// After a successful sign, install was skipped (no / too many USB devices).
    fn warn_install_skipped(&self, reason: &str, kept: &Path);

    /// User-facing failure during a multi-step prompt (password retry, Anisette).
    ///
    /// Default is a no-op: core already logs the same line. GUI shows it in
    /// the window so a retry is not silent.
    fn report_error(&self, _message: &str) {}

    /// Pick or type an Apple ID for `connect`. New emails are allowed.
    fn choose_connect_account(
        &self,
        current: Option<&str>,
        accounts: &[String],
    ) -> Result<String> {
        if accounts.is_empty() && current.is_none() {
            let entered = self.ask("Apple ID email: ")?;
            if entered.is_empty() {
                bail!("Apple ID email is empty");
            }
            return Ok(entered);
        }

        self.say("Choose Apple ID:");
        if current.is_some() {
            self.say("  Enter  keep current");
        }
        for (index, email) in accounts.iter().enumerate() {
            let mark = if current == Some(email.as_str()) {
                " (current)"
            } else {
                ""
            };
            self.say(&format!("  {}  {email}{mark}", index + 1));
        }
        self.say("  Or type a new email");

        let entered = self.ask("> ")?;
        parse_connect_account_choice(&entered, current, accounts)
    }

    /// Pick an already configured Apple ID for `certs` / `sign`. No new emails.
    fn choose_existing_account(
        &self,
        current: Option<&str>,
        accounts: &[String],
    ) -> Result<String> {
        self.say("Choose Apple ID:");
        if current.is_some() {
            self.say("  Enter  keep current");
        }
        for (index, email) in accounts.iter().enumerate() {
            let mark = if current == Some(email.as_str()) {
                " (current)"
            } else {
                ""
            };
            self.say(&format!("  {}  {email}{mark}", index + 1));
        }

        let entered = self.ask("> ")?;
        match parse_existing_account_choice(&entered, current, accounts) {
            Some(email) => Ok(email),
            None if entered.trim().is_empty() => bail!("no current apple_id; pick a listed number"),
            None => {
                bail!("unknown account; pick a listed number (new emails need muxdrome connect)")
            }
        }
    }

    /// Pick, keep, or type an Anisette remote-v3 URL.
    fn choose_anisette_url(
        &self,
        configured: Option<&str>,
        suggestions: &[&str],
    ) -> Result<String> {
        self.say("Choose anisette_url:");
        if configured.is_some() {
            self.say("  Enter  keep current");
        }
        for (index, url) in suggestions.iter().enumerate() {
            let mark = if configured == Some(*url) {
                " (current)"
            } else {
                ""
            };
            self.say(&format!("  {}  {url}{mark}", index + 1));
        }
        self.say("  Or type a full https:// URL");

        let entered = self.ask("> ")?;
        parse_anisette_choice(&entered, configured, suggestions)
    }

    /// Pick one account or all accounts for `quit`.
    fn choose_logout_account(
        &self,
        current: Option<&str>,
        accounts: &[String],
    ) -> Result<LogoutChoice> {
        self.say("Choose account to quit:");
        if current.is_some() {
            self.say("  Enter  current account");
        }
        for (index, email) in accounts.iter().enumerate() {
            let mark = if current == Some(email.as_str()) {
                " (current)"
            } else {
                ""
            };
            self.say(&format!("  {}  {email}{mark}", index + 1));
        }
        self.say("  a  all accounts (also clears shared Anisette state)");

        let entered = self.ask("> ")?;
        parse_logout_choice(&entered, current, accounts)
    }
}

/// Parse connect chooser input: empty → current; `1..n` → list entry; otherwise a new email.
pub fn parse_connect_account_choice(
    entered: &str,
    current: Option<&str>,
    accounts: &[String],
) -> Result<String> {
    let chosen = match entered.trim() {
        "" => match current {
            Some(email) => email.to_string(),
            None => bail!("Apple ID email is empty"),
        },
        other => {
            if let Ok(index) = other.parse::<usize>() {
                if (1..=accounts.len()).contains(&index) {
                    accounts[index - 1].clone()
                } else {
                    other.to_string()
                }
            } else {
                other.to_string()
            }
        }
    };
    if chosen.is_empty() {
        bail!("Apple ID email is empty");
    }
    Ok(chosen)
}

/// Parse chooser input: empty → current; `1..n` → list entry; otherwise exact email match.
pub fn parse_existing_account_choice(
    input: &str,
    current: Option<&str>,
    accounts: &[String],
) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return current.map(str::to_string);
    }
    if let Ok(index) = trimmed.parse::<usize>() {
        if (1..=accounts.len()).contains(&index) {
            return Some(accounts[index - 1].clone());
        }
        return None;
    }
    if accounts.iter().any(|item| item == trimmed) || current == Some(trimmed) {
        return Some(trimmed.to_string());
    }
    None
}

/// Parse Anisette chooser input: empty → current; `1..n` → suggestion; otherwise a URL.
pub fn parse_anisette_choice(
    entered: &str,
    configured: Option<&str>,
    suggestions: &[&str],
) -> Result<String> {
    match entered.trim() {
        "" => match configured {
            Some(current) => Ok(current.to_string()),
            None => {
                log::error!("{MISSING_ANISETTE_URL}");
                bail!("{MISSING_ANISETTE_URL}");
            }
        },
        other => {
            if let Ok(index) = other.parse::<usize>() {
                if (1..=suggestions.len()).contains(&index) {
                    return Ok(suggestions[index - 1].to_string());
                }
            }
            normalize_anisette_url(other)
        }
    }
}

/// Parse quit chooser input: empty → current; `a` → all; `1..n` or listed email → one.
pub fn parse_logout_choice(
    entered: &str,
    current: Option<&str>,
    accounts: &[String],
) -> Result<LogoutChoice> {
    match entered.trim() {
        "" => match current {
            Some(email) => Ok(LogoutChoice::One(email.to_string())),
            None => bail!("no current apple_id; pick a number or a"),
        },
        "a" | "A" => Ok(LogoutChoice::All),
        other => {
            if let Ok(index) = other.parse::<usize>() {
                if (1..=accounts.len()).contains(&index) {
                    return Ok(LogoutChoice::One(accounts[index - 1].clone()));
                }
            }
            if other.is_empty() {
                bail!("no account selected");
            }
            if accounts.iter().any(|item| item == other) || current == Some(other) {
                return Ok(LogoutChoice::One(other.to_string()));
            }
            bail!("unknown account {other}; pick a listed number or a");
        }
    }
}

/// Add `https://` when missing and strip a trailing slash.
pub fn normalize_anisette_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("anisette_url is empty");
    }
    let url = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        bail!("anisette_url must be an http(s) URL");
    }
    Ok(url.trim_end_matches('/').to_string())
}

/// Missing Anisette URL refuses connect before contacting Apple.
pub const MISSING_ANISETTE_URL: &str =
    "anisette_url is not set in config.toml; Apple ID account connect refused before contacting Apple";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_choice_keeps_current_or_accepts_new_email() {
        let accounts = vec!["a@ex.com".into(), "b@ex.com".into()];
        assert_eq!(
            parse_connect_account_choice("", Some("a@ex.com"), &accounts).unwrap(),
            "a@ex.com"
        );
        assert_eq!(
            parse_connect_account_choice("2", Some("a@ex.com"), &accounts).unwrap(),
            "b@ex.com"
        );
        assert_eq!(
            parse_connect_account_choice("new@ex.com", Some("a@ex.com"), &accounts).unwrap(),
            "new@ex.com"
        );
    }

    #[test]
    fn existing_account_choice_parses_enter_index_and_email() {
        let accounts = vec!["a@ex.com".into(), "b@ex.com".into()];
        assert_eq!(
            parse_existing_account_choice("", Some("a@ex.com"), &accounts).as_deref(),
            Some("a@ex.com")
        );
        assert_eq!(
            parse_existing_account_choice("2", Some("a@ex.com"), &accounts).as_deref(),
            Some("b@ex.com")
        );
        assert_eq!(
            parse_existing_account_choice("b@ex.com", Some("a@ex.com"), &accounts).as_deref(),
            Some("b@ex.com")
        );
        assert_eq!(
            parse_existing_account_choice("9", Some("a@ex.com"), &accounts),
            None
        );
        assert_eq!(
            parse_existing_account_choice("new@ex.com", Some("a@ex.com"), &accounts),
            None
        );
    }

    #[test]
    fn anisette_choice_accepts_index_or_url() {
        let suggestions = ["https://mac-ani.jkcoxson.com", "https://ani.iloader.app"];
        assert_eq!(
            parse_anisette_choice("1", None, &suggestions).unwrap(),
            "https://mac-ani.jkcoxson.com"
        );
        assert_eq!(
            parse_anisette_choice("ani.iloader.app", None, &suggestions).unwrap(),
            "https://ani.iloader.app"
        );
        assert!(parse_anisette_choice("", None, &suggestions).is_err());
    }

    #[test]
    fn logout_choice_parses_current_index_and_all() {
        let accounts = vec!["a@ex.com".into(), "b@ex.com".into()];
        assert_eq!(
            parse_logout_choice("", Some("a@ex.com"), &accounts).unwrap(),
            LogoutChoice::One("a@ex.com".into())
        );
        assert_eq!(
            parse_logout_choice("2", Some("a@ex.com"), &accounts).unwrap(),
            LogoutChoice::One("b@ex.com".into())
        );
        assert_eq!(
            parse_logout_choice("a", Some("a@ex.com"), &accounts).unwrap(),
            LogoutChoice::All
        );
    }
}
