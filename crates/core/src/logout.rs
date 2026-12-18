//! Clear local login material from the keychain for a chosen account.
//!
//! Does not remove the email from `config.toml` `accounts`. Single-account
//! logout clears that email's password and cert key. Logging out all accounts
//! also clears the shared Anisette state (`ani_state`).

use std::sync::Arc;

use anyhow::{anyhow, bail, Result};
use isideload::anisette::remote_v3::ANISETTE_STATE_KEY;
use isideload::util::storage::SideloadingStorage;

use crate::config::{self, Config};
use crate::credentials;
use crate::interact::Interact;
use crate::vault::{VaultStorage, KEYCHAIN_SERVICE};

pub enum LogoutTarget {
    One(String),
    All,
}

pub fn run(io: Arc<dyn Interact>) -> Result<()> {
    let (path, cfg) = config::load()?;
    log::info!("config path {}", path.display());

    let target = choose_logout_account(&cfg, io.as_ref())?;
    match target {
        LogoutTarget::One(email) => logout_one(&path, &email),
        LogoutTarget::All => logout_all(&path, &cfg),
    }
}

/// Clear one account's password and cert key. Config emails stay.
pub fn logout_one(path: &std::path::Path, email: &str) -> Result<()> {
    let storage = VaultStorage::muxdrome();
    log::info!("logging out {email}");
    let removed = clear_account(&storage, email)?;
    log::info!("apple_id / accounts left unchanged in {}", path.display());
    report_removed(removed);
    Ok(())
}

/// Clear every known account and the shared Anisette state.
pub fn logout_all(path: &std::path::Path, cfg: &Config) -> Result<()> {
    let storage = VaultStorage::muxdrome();
    log::info!("logging out all accounts");
    let mut removed = 0u32;
    for email in &cfg.accounts {
        removed += clear_account(&storage, email)?;
    }
    if let Some(current) = cfg.apple_id.as_deref() {
        if !cfg.accounts.iter().any(|item| item == current) {
            removed += clear_account(&storage, current)?;
        }
    }
    removed += delete_item(&storage, ANISETTE_STATE_KEY)?;
    log::info!("apple_id / accounts left unchanged in {}", path.display());
    report_removed(removed);
    Ok(())
}

fn report_removed(removed: u32) {
    if removed == 0 {
        log::info!("nothing to clear in keychain service {KEYCHAIN_SERVICE}");
    } else {
        log::info!("logout cleared {removed} keychain item(s) from service {KEYCHAIN_SERVICE}");
    }
}

fn choose_logout_account(cfg: &Config, io: &dyn Interact) -> Result<LogoutTarget> {
    let current = cfg.apple_id.as_deref();
    let accounts = &cfg.accounts;

    match current {
        Some(email) => log::info!("apple_id {email}"),
        None => log::info!("apple_id not set"),
    }
    if accounts.is_empty() {
        log::info!("accounts (none)");
    } else {
        log::info!("accounts {}", accounts.join(", "));
    }

    if accounts.is_empty() && current.is_none() {
        bail!("no accounts in config.toml; nothing to log out");
    }

    io.say("Choose account to log out:");
    if current.is_some() {
        io.say("  Enter  current account");
    }
    for (index, email) in accounts.iter().enumerate() {
        let mark = if current == Some(email.as_str()) {
            " (current)"
        } else {
            ""
        };
        io.say(&format!("  {}  {email}{mark}", index + 1));
    }
    io.say("  a  all accounts (also clears shared Anisette state)");

    let entered = io.ask("> ")?;
    match entered.as_str() {
        "" => match current {
            Some(email) => Ok(LogoutTarget::One(email.to_string())),
            None => bail!("no current apple_id; pick a number or a"),
        },
        "a" | "A" => Ok(LogoutTarget::All),
        other => {
            if let Ok(index) = other.parse::<usize>() {
                if (1..=accounts.len()).contains(&index) {
                    return Ok(LogoutTarget::One(accounts[index - 1].clone()));
                }
            }
            let email = other.trim();
            if email.is_empty() {
                bail!("no account selected");
            }
            if accounts.iter().any(|item| item == email) || current == Some(email) {
                return Ok(LogoutTarget::One(email.to_string()));
            }
            bail!("unknown account {email}; pick a listed number or a");
        }
    }
}

pub fn clear_account(storage: &VaultStorage, email: &str) -> Result<u32> {
    let mut removed = 0u32;
    removed += delete_item(storage, &credentials::cert_key(email))?;
    if credentials::delete_password(email)? {
        log::info!(
            "removed keychain {KEYCHAIN_SERVICE}/{}",
            credentials::password_key(email)
        );
        removed += 1;
    } else {
        log::info!(
            "no keychain item {KEYCHAIN_SERVICE}/{}",
            credentials::password_key(email)
        );
    }
    Ok(removed)
}

fn delete_item(storage: &VaultStorage, key: &str) -> Result<u32> {
    match storage.delete(key) {
        Ok(true) => {
            log::info!("removed keychain {KEYCHAIN_SERVICE}/{key}");
            Ok(1)
        }
        Ok(false) => {
            log::info!("no keychain item {KEYCHAIN_SERVICE}/{key}");
            Ok(0)
        }
        Err(err) => Err(anyhow!(
            "failed to delete keychain {KEYCHAIN_SERVICE}/{key}: {err}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_account_uses_credentials_cert_key() {
        let key = credentials::cert_key("dev@example.com");
        assert!(key.ends_with("/key"), "{key}");
        assert_eq!(key.len(), 64 + "/key".len());
    }
}
