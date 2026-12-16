//! Apple ID password in the keychain (never in config.toml).
//!
//! isideload does not persist Apple login sessions, so consecutive `login`
//! runs reuse this keychain password instead of prompting every time.

use anyhow::{anyhow, bail, Result};
use isideload::util::keyring_storage::KeyringStorage;
use isideload::util::storage::SideloadingStorage;

use crate::login::KEYCHAIN_SERVICE;

pub fn password_key(email: &str) -> String {
    format!("password:{email}")
}

pub fn load_password(email: &str) -> Result<Option<String>> {
    let storage = KeyringStorage::new(KEYCHAIN_SERVICE.to_string());
    match storage.retrieve(&password_key(email)) {
        Ok(Some(value)) if !value.is_empty() => Ok(Some(value)),
        Ok(_) => Ok(None),
        Err(err) => Err(anyhow!(
            "failed to read keychain password for {email}: {err}"
        )),
    }
}

pub fn save_password(email: &str, password: &str) -> Result<()> {
    if password.is_empty() {
        bail!("refusing to store an empty password");
    }
    let storage = KeyringStorage::new(KEYCHAIN_SERVICE.to_string());
    storage
        .store(&password_key(email), password)
        .map_err(|err| anyhow!("failed to store keychain password for {email}: {err}"))?;
    Ok(())
}

pub fn delete_password(email: &str) -> Result<bool> {
    let storage = KeyringStorage::new(KEYCHAIN_SERVICE.to_string());
    storage
        .delete(&password_key(email))
        .map_err(|err| anyhow!("failed to delete keychain password for {email}: {err}"))
}

/// Prefer keychain password; only prompt when missing.
/// `logout` clears the stored password so the next login asks again.
pub fn resolve_password(email: &str) -> Result<String> {
    if let Some(stored) = load_password(email)? {
        log::info!("using keychain password for {email}");
        return Ok(stored);
    }
    prompt_password(email)
}

/// Always ask on the terminal. Empty input cancels login.
pub fn prompt_password(email: &str) -> Result<String> {
    eprintln!("Apple ID: {email}");
    let password = rpassword::prompt_password("Apple ID password: ")
        .map_err(|err| anyhow!("failed to read password: {err}"))?;
    if password.is_empty() {
        bail!("login cancelled: empty password");
    }
    Ok(password)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_key_includes_email() {
        assert_eq!(
            password_key("dev@example.com"),
            "password:dev@example.com"
        );
    }
}
