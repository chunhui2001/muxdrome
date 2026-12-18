//! Toolkit-agnostic doctor status for every GUI shell.
//!
//! Shells call [`load_snapshot`] and render the same fields. Login and IPA
//! picking stay out of this module.

use muxdrome_core::{DoctorSnapshot, KeychainSession};

/// Load the same summary `muxdrome doctor` reports.
pub async fn load_snapshot() -> anyhow::Result<DoctorSnapshot> {
    muxdrome_core::doctor_snapshot().await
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

pub fn apple_id_label(snapshot: &DoctorSnapshot) -> String {
    match snapshot.apple_id.as_deref() {
        Some(email) => mask_email(email),
        None => "not set".into(),
    }
}

pub fn config_file_label(snapshot: &DoctorSnapshot) -> &'static str {
    if snapshot.config_present {
        "present"
    } else {
        "missing"
    }
}

pub fn usbmuxd_label(snapshot: &DoctorSnapshot) -> &'static str {
    if snapshot.usbmuxd_reachable {
        "reachable"
    } else {
        "unreachable"
    }
}

pub fn devices_label(snapshot: &DoctorSnapshot) -> String {
    format!(
        "total {}  usb {}",
        snapshot.devices_total, snapshot.devices_usb
    )
}

pub fn needs_login_banner(snapshot: &DoctorSnapshot) -> bool {
    snapshot.config_present
        && (snapshot.apple_id.is_none()
            || matches!(
                snapshot.session,
                KeychainSession::None | KeychainSession::Missing
            ))
}

pub const PAGE_HINT: &str =
    "Read-only status (same fields as muxdrome doctor). Use the CLI to connect an Apple ID account or sign.";
pub const CONFIG_MISSING_HINT: &str =
    "Run muxdrome connect in the terminal to connect an Apple ID account.";
pub const NEED_LOGIN_HINT: &str =
    "No keychain session for the current Apple ID account. Run muxdrome connect in the terminal to connect that Apple ID account.";
pub const LOAD_ERROR: &str = "could not read status";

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
}
