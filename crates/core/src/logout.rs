//! Clear local connect material from the keychain for a chosen account.
//!
//! Does not remove the email from `config.toml` `accounts`. Quitting a single
//! account clears that email's password and cert key. Quitting all accounts
//! also clears Anisette identities (`ani_state` and per-URL `ani_state:<url>`).

use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use isideload::anisette::remote_v3::ANISETTE_STATE_KEY;
use isideload::util::storage::SideloadingStorage;

use crate::config::{self, Config};
use crate::credentials;
use crate::interact::Interact;
use crate::vault::{KEYCHAIN_SERVICE, VaultStorage};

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
    log::info!("quitting {email}");
    let removed = clear_account(&storage, email)?;
    log::info!("apple_id / accounts left unchanged in {}", path.display());
    report_removed(removed);
    Ok(())
}

/// Clear every known account and the shared Anisette state.
pub fn logout_all(path: &std::path::Path, cfg: &Config) -> Result<()> {
    let storage = VaultStorage::muxdrome();
    log::info!("quitting all accounts");
    let mut removed = 0u32;
    for email in &cfg.accounts {
        removed += clear_account(&storage, email)?;
    }
    if let Some(current) = cfg.apple_id.as_deref() {
        if !cfg.accounts.iter().any(|item| item == current) {
            removed += clear_account(&storage, current)?;
        }
    }
    removed += delete_anisette_identities(&storage)?;
    log::info!("apple_id / accounts left unchanged in {}", path.display());
    report_removed(removed);
    Ok(())
}

fn report_removed(removed: u32) {
    if removed == 0 {
        log::info!("nothing to clear in keychain service {KEYCHAIN_SERVICE}");
    } else {
        log::info!("quit cleared {removed} keychain item(s) from service {KEYCHAIN_SERVICE}");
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
        bail!("no accounts in config.toml; nothing to quit");
    }

    match io.choose_logout_account(current, accounts)? {
        crate::interact::LogoutChoice::One(email) => Ok(LogoutTarget::One(email)),
        crate::interact::LogoutChoice::All => Ok(LogoutTarget::All),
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

fn delete_anisette_identities(storage: &VaultStorage) -> Result<u32> {
    let keys = anisette_identity_keys_to_clear(storage.keys_with_prefix("ani_state:")?);
    let mut removed = 0u32;
    for key in keys {
        removed += delete_item(storage, &key)?;
    }
    Ok(removed)
}

fn anisette_identity_keys_to_clear(mut keys: Vec<String>) -> Vec<String> {
    if !keys.iter().any(|key| key == ANISETTE_STATE_KEY) {
        keys.push(ANISETTE_STATE_KEY.to_string());
    }
    keys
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

    #[test]
    fn quit_all_clears_legacy_and_per_url_identities() {
        let keys = anisette_identity_keys_to_clear(vec![
            "ani_state:https://ani.iloader.app".into(),
            "ani_state:https://new.ani.sidestore.io".into(),
        ]);
        assert!(keys.contains(&ANISETTE_STATE_KEY.to_string()));
        assert!(keys.iter().any(|key| key.contains("iloader")));
        assert!(keys.iter().any(|key| key.contains("sidestore")));
        assert_eq!(
            anisette_identity_keys_to_clear(Vec::new()),
            vec![ANISETTE_STATE_KEY]
        );
    }
}
