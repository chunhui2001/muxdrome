//! Clear local login material from the keychain for a chosen account.
//!
//! Does not remove the email from `config.toml` `accounts`. Single-account
//! logout clears that email's password and cert key. Logging out all accounts
//! also clears the shared Anisette state (`ani_state`).

use std::io::{self, Write};

use anyhow::{anyhow, bail, Result};
use isideload::anisette::remote_v3::ANISETTE_STATE_KEY;
use isideload::util::keyring_storage::KeyringStorage;
use isideload::util::storage::SideloadingStorage;
use sha2::{Digest, Sha256};

use crate::config::{self, Config};
use crate::credentials;
use crate::login::KEYCHAIN_SERVICE;

enum LogoutTarget {
    One(String),
    All,
}

pub fn run() -> Result<()> {
    let (path, cfg) = config::load()?;
    log::info!("config path {}", path.display());

    let target = choose_logout_account(&cfg)?;
    let storage = KeyringStorage::new(KEYCHAIN_SERVICE.to_string());
    let mut removed = 0u32;

    match target {
        LogoutTarget::One(email) => {
            log::info!("logging out {email}");
            removed += clear_account(&storage, &email)?;
            log::info!("apple_id / accounts left unchanged in {}", path.display());
        }
        LogoutTarget::All => {
            log::info!("logging out all accounts");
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
        }
    }

    if removed == 0 {
        log::info!("nothing to clear in keychain service {KEYCHAIN_SERVICE}");
    } else {
        log::info!("logout cleared {removed} keychain item(s) from service {KEYCHAIN_SERVICE}");
    }
    Ok(())
}

fn choose_logout_account(cfg: &Config) -> Result<LogoutTarget> {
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

    eprintln!("Choose account to log out:");
    if current.is_some() {
        eprintln!("  Enter  current account");
    }
    for (index, email) in accounts.iter().enumerate() {
        let mark = if current == Some(email.as_str()) {
            " (current)"
        } else {
            ""
        };
        eprintln!("  {}  {email}{mark}", index + 1);
    }
    eprintln!("  a  all accounts (also clears shared Anisette state)");

    let entered = prompt_line("> ")?;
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

fn clear_account(storage: &KeyringStorage, email: &str) -> Result<u32> {
    let mut removed = 0u32;
    let cert_key = format!("{}/key", email_hash(email));
    removed += delete_item(storage, &cert_key)?;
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

fn delete_item(storage: &KeyringStorage, key: &str) -> Result<u32> {
    match storage.delete(key) {
        Ok(true) => {
            log::info!("removed keychain {KEYCHAIN_SERVICE}/{key}");
            Ok(1)
        }
        Ok(false) => {
            log::info!("no keychain item {KEYCHAIN_SERVICE}/{key}");
            Ok(0)
        }
        Err(err) => Err(anyhow!("failed to delete keychain {KEYCHAIN_SERVICE}/{key}: {err}")),
    }
}

fn email_hash(email: &str) -> String {
    let digest = Sha256::digest(email.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn prompt_line(prompt: &str) -> Result<String> {
    eprint!("{prompt}");
    let _ = io::stderr().flush();
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|err| anyhow!("failed to read input: {err}"))?;
    Ok(line.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_hash_is_stable_hex() {
        let hash = email_hash("dev@example.com");
        assert_eq!(hash.len(), 64);
        assert!(hash.chars().all(|ch| ch.is_ascii_hexdigit()));
        assert_eq!(hash, email_hash("dev@example.com"));
    }
}
