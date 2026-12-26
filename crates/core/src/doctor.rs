//! Init + config + a short status block: usbmuxd, keychain session, USB count.

use std::path::PathBuf;

use anyhow::Result;

use crate::config::{self, Config};
use crate::credentials;
use crate::devices;
use crate::{idevice_version, isideload_version};

/// Keychain session for the current Apple ID. Never carries the password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeychainSession {
    /// No `apple_id` in config.
    None,
    Present,
    Missing,
    Unknown,
}

/// Read-only `doctor` summary shared by CLI logs and the GUI status page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctorSnapshot {
    pub config_path: PathBuf,
    pub config_present: bool,
    pub apple_id: Option<String>,
    pub session: KeychainSession,
    pub usbmuxd_reachable: bool,
    pub devices_total: usize,
    pub devices_usb: usize,
    pub isideload_version: &'static str,
    pub idevice_version: &'static str,
}

/// Collect the same fields `doctor` prints. Does not write files or log secrets.
pub async fn snapshot() -> Result<DoctorSnapshot> {
    let inspected = config::inspect()?;
    let session = keychain_session(&inspected.config);
    snapshot_for_config(inspected, session).await
}

/// Collect GUI status without probing the keychain.
///
/// The GUI can show devices and the configured account without reading a
/// stored password. `Unknown` indicates that the keychain session was not
/// checked.
pub async fn snapshot_without_keychain() -> Result<DoctorSnapshot> {
    let inspected = config::inspect()?;
    snapshot_for_config(inspected, KeychainSession::Unknown).await
}

async fn snapshot_for_config(
    inspected: config::InspectedConfig,
    session: KeychainSession,
) -> Result<DoctorSnapshot> {
    let (usbmuxd_reachable, devices_total, devices_usb) = device_counts().await;
    Ok(DoctorSnapshot {
        config_path: inspected.path,
        config_present: inspected.present,
        apple_id: inspected.config.apple_id,
        session,
        usbmuxd_reachable,
        devices_total,
        devices_usb,
        isideload_version: isideload_version(),
        idevice_version: idevice_version(),
    })
}

/// Log the same `doctor` summary the CLI has always printed.
pub async fn run() -> Result<()> {
    log::info!("isideload init ok");
    log::info!("isideload version {}", isideload_version());
    log::info!("idevice version {}", idevice_version());
    let cfg = config::doctor_report()?;
    session_summary(&cfg);
    device_summary().await;
    Ok(())
}

fn keychain_session(cfg: &Config) -> KeychainSession {
    let Some(email) = cfg.apple_id.as_deref() else {
        return KeychainSession::None;
    };
    match credentials::load_password(email) {
        Ok(Some(_)) => KeychainSession::Present,
        Ok(None) => KeychainSession::Missing,
        Err(_) => KeychainSession::Unknown,
    }
}

fn session_summary(cfg: &Config) {
    let Some(email) = cfg.apple_id.as_deref() else {
        log::info!("keychain session none (no apple_id)");
        return;
    };
    match credentials::load_password(email) {
        Ok(Some(_)) => log::info!("keychain session present for {email}"),
        Ok(None) => log::info!("keychain session missing for {email}"),
        Err(err) => log::info!("keychain session unknown for {email}: {err}"),
    }
}

async fn device_counts() -> (bool, usize, usize) {
    match devices::list().await {
        Ok(listed) => {
            let usb = listed
                .iter()
                .filter(|device| device.connection == "USB")
                .count();
            (true, listed.len(), usb)
        }
        Err(_) => (false, 0, 0),
    }
}

async fn device_summary() {
    match devices::list().await {
        Ok(listed) => {
            let usb = listed
                .iter()
                .filter(|device| device.connection == "USB")
                .count();
            log::info!("usbmuxd reachable");
            log::info!("devices total {} usb {}", listed.len(), usb);
        }
        Err(err) => {
            log::info!("usbmuxd unreachable");
            log::info!("devices total 0 usb 0");
            log::debug!("usbmuxd: {}", err.detail);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_none_without_apple_id() {
        let cfg = Config {
            apple_id: None,
            accounts: Vec::new(),
            anisette: None,
            anisette_url: None,
            anisette_urls: Vec::new(),
        };
        assert_eq!(keychain_session(&cfg), KeychainSession::None);
    }
}
