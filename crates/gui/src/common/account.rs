//! Toolkit-agnostic Apple ID connect / quit helpers for every GUI shell.
//!
//! Shells drive [`muxdrome_core::connect`] through [`super::interact::GuiBridge`].
//! Passwords stay in the password field and the keychain; this module never
//! writes config secrets.

use std::sync::Arc;

use muxdrome_core::{inspect_config, logout_one, DoctorSnapshot, Interact, KeychainSession};

use super::interact::GuiBridge;
use super::status::mask_email;

#[allow(dead_code)]
pub const CONFIG_MISSING_HINT: &str =
    "No config file yet. Connect an Apple ID account here; muxdrome will write non-secret fields.";

pub const QUIT_OK: &str = "Disconnected the current Apple ID account. Keychain session is missing.";
pub const QUIT_NONE: &str = "No current Apple ID account to disconnect.";
pub const CANCELLED: &str = "Apple ID account connect cancelled";
pub const TWO_FACTOR_BAD: &str = "verification code incorrect";
pub const TWO_FACTOR_UNKNOWN: &str = "verification code incorrect; choose another 2FA method";

/// User-visible connect / quit failure: one line, no cause chain.
pub fn user_facing_error(err: &anyhow::Error) -> String {
    let text = err.to_string();
    let line = text.lines().next().unwrap_or(text.as_str()).trim();
    if line.is_empty() {
        "Apple ID account connect failed; retry, or run with RUST_LOG=debug for detail".into()
    } else {
        line.to_string()
    }
}

pub fn can_disconnect(snapshot: &DoctorSnapshot) -> bool {
    snapshot.apple_id.is_some()
        && matches!(
            snapshot.session,
            KeychainSession::Present | KeychainSession::Unknown
        )
}

/// ON when the current Apple ID has a keychain session.
pub fn account_connected(snapshot: &DoctorSnapshot) -> bool {
    can_disconnect(snapshot)
}

/// Known Apple IDs from config. Current account first; passwords stay out.
pub fn known_accounts() -> (Option<String>, Vec<String>) {
    let Ok(inspected) = inspect_config() else {
        return (None, Vec::new());
    };
    let current = inspected.config.apple_id.filter(|value| !value.is_empty());
    let mut accounts = Vec::new();
    if let Some(email) = current.as_ref() {
        accounts.push(email.clone());
    }
    for email in inspected.config.accounts {
        if email.is_empty() {
            continue;
        }
        if !accounts.iter().any(|item| item == &email) {
            accounts.push(email);
        }
    }
    (current, accounts)
}

/// Run `connect` on a worker thread so a blocking Interact wait cannot freeze the window.
pub async fn connect_on_worker(bridge: GuiBridge) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("muxdrome-connect".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let result = match runtime {
                Ok(runtime) => runtime.block_on(async move {
                    let io: Arc<dyn Interact> = Arc::new(bridge);
                    muxdrome_core::connect(io)
                        .await
                        .map_err(|err| user_facing_error(&err))
                }),
                Err(err) => Err(format!("connect runtime failed: {err}")),
            };
            let _ = tx.send(result);
        })
        .map_err(|err| format!("connect worker failed: {err}"))?;
    rx.await
        .unwrap_or_else(|_| Err("connect worker dropped".into()))
}

/// Run disconnect on a worker thread (keychain I/O).
pub async fn disconnect_on_worker() -> Result<String, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("muxdrome-quit".into())
        .spawn(move || {
            let result = disconnect_current().map_err(|err| user_facing_error(&err));
            let _ = tx.send(result);
        })
        .map_err(|err| format!("disconnect worker failed: {err}"))?;
    rx.await
        .unwrap_or_else(|_| Err("disconnect worker dropped".into()))
}

/// Clear the current account's keychain password and cert key. Config emails stay.
pub fn disconnect_current() -> anyhow::Result<String> {
    let inspected = inspect_config()?;
    let Some(email) = inspected.config.apple_id.filter(|value| !value.is_empty()) else {
        anyhow::bail!("{QUIT_NONE}");
    };
    logout_one(&inspected.path, &email)?;
    log::info!("gui quit current account {}", mask_email(&email));
    Ok(QUIT_OK.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_facing_error_keeps_first_line_only() {
        let err = anyhow::anyhow!("Apple ID password or account rejected: bad\nstack");
        assert_eq!(
            user_facing_error(&err),
            "Apple ID password or account rejected: bad"
        );
    }
}
