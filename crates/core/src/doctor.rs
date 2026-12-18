//! Init + config + a short status block: usbmuxd, keychain session, USB count.

use anyhow::Result;

use crate::config::{self, Config};
use crate::credentials;
use crate::devices;
use crate::{idevice_version, isideload_version};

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
