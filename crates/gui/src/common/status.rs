//! Toolkit-agnostic doctor status for every GUI shell.
//!
//! Shells call [`load_snapshot`] and render the same fields without probing
//! the keychain. Login and IPA picking stay out of this module.

use std::sync::Arc;

use muxdrome_core::{DoctorSnapshot, Interact, KeychainSession, ListedDevice};

use super::copy::{self, window_error};
use super::interact::GuiBridge;

/// Load the same summary `muxdrome doctor` reports.
async fn load_snapshot() -> anyhow::Result<DoctorSnapshot> {
    muxdrome_core::doctor_snapshot_without_keychain().await
}

/// Load status on a worker thread so a shell executor is not tied to tokio.
pub async fn snapshot_on_worker() -> Result<DoctorSnapshot, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("muxdrome-status".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let result = match runtime {
                Ok(runtime) => runtime
                    .block_on(load_snapshot())
                    .map_err(|err| err.to_string()),
                Err(err) => Err(format!("status runtime failed: {err}")),
            };
            let _ = tx.send(result);
        })
        .map_err(|err| format!("status worker failed: {err}"))?;
    rx.await
        .unwrap_or_else(|_| Err("status worker dropped".into()))
}

/// Load certificates on a worker thread without blocking a shell.
pub async fn certs_on_worker(
    bridge: GuiBridge,
) -> Result<Vec<muxdrome_core::CertificateInfo>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("muxdrome-certs".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let result = match runtime {
                Ok(runtime) => {
                    let io: Arc<dyn Interact> = Arc::new(bridge);
                    runtime
                        .block_on(muxdrome_core::list_certs(io))
                        .map_err(|err| window_error(&err.to_string()))
                }
                Err(err) => Err(format!("certs runtime failed: {err}")),
            };
            let _ = tx.send(result);
        })
        .map_err(|err| format!("certs worker failed: {err}"))?;
    rx.await
        .unwrap_or_else(|_| Err("certs worker dropped".into()))
}

/// Revoke a certificate by serial number on a worker thread.
pub async fn revoke_cert_on_worker(serial_number: String, bridge: GuiBridge) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("muxdrome-revoke-cert".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let result = match runtime {
                Ok(runtime) => {
                    let io: Arc<dyn Interact> = Arc::new(bridge);
                    runtime
                        .block_on(muxdrome_core::revoke_cert_by_serial(&serial_number, io))
                        .map_err(|err| window_error(&err.to_string()))
                }
                Err(err) => Err(format!("revoke runtime failed: {err}")),
            };
            let _ = tx.send(result);
        })
        .map_err(|err| format!("revoke worker failed: {err}"))?;
    rx.await
        .unwrap_or_else(|_| Err("revoke worker dropped".into()))
}

/// Load the live device rows on a worker thread without blocking a shell.
pub async fn devices_on_worker() -> Result<Vec<ListedDevice>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("muxdrome-devices".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let result = match runtime {
                Ok(runtime) => runtime
                    .block_on(muxdrome_core::list_devices())
                    .map_err(|err| err.to_string()),
                Err(err) => Err(format!("device-list runtime failed: {err}")),
            };
            let _ = tx.send(result);
        })
        .map_err(|err| format!("device-list worker failed: {err}"))?;
    rx.await
        .unwrap_or_else(|_| Err("device-list worker dropped".into()))
}

/// Log a non-secret status line after a successful refresh.
pub fn log_snapshot(snapshot: &DoctorSnapshot) {
    log::info!(
        "gui status config_present={} apple_id={} session={} usbmuxd={} devices total {} usb {} isideload {} idevice {}",
        snapshot.config_present,
        snapshot
            .apple_id
            .as_deref()
            .map(mask_email)
            .unwrap_or_else(|| "not set".into()),
        session_label(snapshot.session),
        if snapshot.usbmuxd_reachable {
            "reachable"
        } else {
            "unreachable"
        },
        snapshot.devices_total,
        snapshot.devices_usb,
        snapshot.isideload_version,
        snapshot.idevice_version
    );
}

/// Mask an email for on-screen display: keep the first local character and domain.
pub fn mask_email(email: &str) -> String {
    let Some((local, domain)) = email.split_once('@') else {
        return "***".into();
    };
    if local.is_empty() || domain.is_empty() {
        return "***".into();
    }
    let first = local.chars().next().unwrap_or('*');
    format!("{first}***@{domain}")
}

pub fn session_label(session: KeychainSession) -> &'static str {
    match session {
        KeychainSession::None => "none",
        KeychainSession::Present => "present",
        KeychainSession::Missing => "missing",
        KeychainSession::Unknown => "unknown",
    }
}

#[allow(dead_code)]
pub fn apple_id_label(snapshot: &DoctorSnapshot) -> String {
    match snapshot.apple_id.as_deref() {
        Some(email) => mask_email(email),
        None => "not set".into(),
    }
}

#[allow(dead_code)]
pub fn config_file_label(snapshot: &DoctorSnapshot) -> &'static str {
    if snapshot.config_present {
        "present"
    } else {
        "missing"
    }
}

#[allow(dead_code)]
pub fn usbmuxd_label(snapshot: &DoctorSnapshot) -> &'static str {
    if snapshot.usbmuxd_reachable {
        "reachable"
    } else {
        "unreachable"
    }
}

#[allow(dead_code)]
pub fn devices_label(snapshot: &DoctorSnapshot) -> String {
    format!(
        "total {}  usb {}",
        snapshot.devices_total, snapshot.devices_usb
    )
}

#[allow(dead_code)]
pub fn needs_login_banner(snapshot: &DoctorSnapshot) -> bool {
    snapshot.config_present
        && (snapshot.apple_id.is_none()
            || matches!(
                snapshot.session,
                KeychainSession::None | KeychainSession::Missing
            ))
}

/// Label / value rows shared by every shell. Iteration 9 menu reuses these.
#[allow(dead_code)]
pub fn status_rows(snapshot: &DoctorSnapshot) -> [(&'static str, String); 8] {
    [
        ("Config path", snapshot.config_path.display().to_string()),
        ("Config file", config_file_label(snapshot).into()),
        ("Apple ID", apple_id_label(snapshot)),
        ("Keychain session", session_label(snapshot.session).into()),
        ("usbmuxd", usbmuxd_label(snapshot).into()),
        ("Devices", devices_label(snapshot)),
        ("isideload", snapshot.isideload_version.into()),
        ("idevice", snapshot.idevice_version.into()),
    ]
}

pub fn doctor_rows_text(snapshot: &DoctorSnapshot) -> String {
    status_rows(snapshot)
        .into_iter()
        .map(|(name, value)| format!("{name}: {value}"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn doctor_report(snapshot: &DoctorSnapshot) -> String {
    format!("Info\n{}", doctor_rows_text(snapshot))
}

#[allow(dead_code)]
pub fn config_missing_message(snapshot: &DoctorSnapshot) -> String {
    copy::config_missing_banner(&snapshot.config_path, super::account::CONFIG_MISSING_HINT)
}

#[allow(dead_code)]
pub const LOAD_ERROR: &str = crate::common::copy::LOAD_ERROR;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_email_keeps_first_local_char_and_domain() {
        assert_eq!(mask_email("dev@example.com"), "d***@example.com");
        assert_eq!(mask_email("a@b.c"), "a***@b.c");
        assert_eq!(mask_email("not-an-email"), "***");
        assert_eq!(mask_email("@example.com"), "***");
    }

    #[test]
    fn doctor_report_contains_copyable_masked_status_rows() {
        let snapshot = DoctorSnapshot {
            config_path: "/tmp/muxdrome/config.toml".into(),
            config_present: true,
            apple_id: Some("dev@example.com".into()),
            session: KeychainSession::Present,
            usbmuxd_reachable: true,
            devices_total: 1,
            devices_usb: 1,
            isideload_version: "test",
            idevice_version: "test",
        };
        let report = doctor_report(&snapshot);

        assert!(report.starts_with("Info\n"));
        assert!(report.contains("Apple ID: d***@example.com"));
        assert!(!report.contains("dev@example.com"));
    }
}
