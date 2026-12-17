//! Apple ID password in the keychain vault (never in config.toml).
//!
//! isideload does not persist Apple login sessions, so consecutive `login`
//! runs reuse this stored password instead of prompting every time. The vault
//! shares one keychain item with Anisette state and cert keys (see `vault`).

use anyhow::{anyhow, bail, Result};
use isideload::util::storage::SideloadingStorage;

use crate::vault::VaultStorage;

pub fn password_key(email: &str) -> String {
    format!("password:{email}")
}

pub fn load_password(email: &str) -> Result<Option<String>> {
    match VaultStorage::muxdrome().retrieve(&password_key(email)) {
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
    VaultStorage::muxdrome()
        .store(&password_key(email), password)
        .map_err(|err| anyhow!("failed to store keychain password for {email}: {err}"))?;
    Ok(())
}

pub fn delete_password(email: &str) -> Result<bool> {
    VaultStorage::muxdrome()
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

/// Cert private-key storage key used by isideload (`{sha256(email)}/key`).
pub fn cert_key(email: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(email.as_bytes());
    let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{hash}/key")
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

    #[test]
    fn cert_key_is_stable_hex_path() {
        let key = cert_key("dev@example.com");
        assert!(key.ends_with("/key"), "{key}");
        assert_eq!(key, cert_key("dev@example.com"));
        assert_ne!(key, cert_key("other@example.com"));
    }
}
