//! Fixed user-facing error copy for Phase 1.
//!
//! `error` logs one line (cause + next step). Underlying library text goes to
//! `debug` only (`RUST_LOG=debug`). Do not set `DEBUG_SENSITIVE` by default.

use std::fmt;

use crate::devices;

/// Selected Apple ID has no keychain session; connect that account first.
pub const NOT_LOGGED_IN: &str = "Apple ID account not connected; run muxdrome connect first";

/// Error already printed as a WARN line; CLI should not add `Error:` and exits 0.
#[derive(Debug)]
pub struct Warned {
    message: String,
}

impl Warned {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for Warned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Warned {}

/// Wrap a message that the caller already logged with `log::warn!`.
pub fn warned(message: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(Warned::new(message))
}

/// True when the failure was already emitted as a warning log line.
pub fn already_warned(err: &anyhow::Error) -> bool {
    err.chain()
        .any(|cause| cause.downcast_ref::<Warned>().is_some())
}

/// Certificate limit reached and the user refused (or cancelled) revoke.
pub const CERT_LIMIT_REFUSED: &str =
    "certificate limit reached; existing certificates were not revoked \
(revoking would invalidate apps already signed with them)";

/// Free Apple ID weekly App ID quota exhausted.
pub const APP_ID_QUOTA: &str = "Apple free-account App ID limit reached for this week; \
cannot create new App IDs until the weekly quota resets";

/// Device pairing / trust missing.
pub const NOT_PAIRED_OR_TRUSTED: &str =
    "device is not paired or not trusted; unlock the iPhone and tap Trust, \
or open Settings → General → VPN & Device Management";

/// iOS rejected the install for entitlements / provisioning / signature scope.
pub const INSTALL_REJECTED: &str =
    "install rejected by iOS (entitlements or provisioning out of free-signing scope); \
check the app capabilities, not a generic install failure";

/// Profile on the signed app does not list this device UDID.
pub const PROFILE_MISSING_DEVICE: &str = "provisioning profile does not include this device; \
register the iPhone with this Apple ID and run muxdrome install again";

/// iOS 16+ Developer Mode is required to install development-signed apps.
pub const DEVELOPER_MODE_OFF: &str =
    "Developer Mode is off; on the iPhone open Settings → Privacy & Security → \
Developer Mode, restart, confirm, then run muxdrome install again";

/// IPA / zip / payload is unreadable.
pub const INVALID_IPA: &str = "invalid IPA: package is not a readable iOS app archive";

/// Anisette server unreachable or misconfigured.
pub const ANISETTE_UNAVAILABLE: &str = "Anisette is unavailable; check anisette_url and try again";

/// Apple GSA HTTP 503 / temporarily unavailable (not an identity reject).
pub const GSA_UNAVAILABLE: &str = "Apple login is temporarily unavailable; muxdrome will retry";

/// Apple GSA -29004: the fake Mac identity was refused (not the Apple ID).
pub const IDENTITY_MISMATCH: &str =
    "Apple rejected this device identity; muxdrome will try a new one";

/// Password / account rejected (no Apple detail).
pub const PASSWORD_REJECTED: &str =
    "Apple ID password or account rejected; run muxdrome connect again";

/// usbmuxd unreachable — same wording as `devices`.
pub const USBMUXD_UNREACHABLE: &str = devices::UNREACHABLE;

pub fn verification_failed(command: &str) -> String {
    format!("verification code failed; run muxdrome {command} again")
}

/// Classify a signing / portal failure into a fixed user line.
///
/// Returns `None` when nothing matched (caller supplies a generic fallback).
pub fn classify_sign_like(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();

    if looks_like_cert_limit(&lower) {
        return Some(CERT_LIMIT_REFUSED.to_string());
    }
    if looks_like_app_id_quota(&lower) {
        return Some(APP_ID_QUOTA.to_string());
    }
    if looks_like_invalid_ipa(&lower) {
        return Some(INVALID_IPA.to_string());
    }
    if looks_like_identity_mismatch(text) {
        return Some(IDENTITY_MISMATCH.to_string());
    }
    if looks_like_password_rejection(text) {
        return Some(PASSWORD_REJECTED.to_string());
    }
    if looks_like_anisette(&lower) {
        return Some(ANISETTE_UNAVAILABLE.to_string());
    }
    if looks_like_verification(&lower) {
        return Some(verification_failed("sign"));
    }
    None
}

/// Classify an install-time failure (includes device / pairing / reject).
pub fn classify_install_like(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();

    if looks_like_cert_limit(&lower) {
        return Some(CERT_LIMIT_REFUSED.to_string());
    }
    if looks_like_app_id_quota(&lower) {
        return Some(APP_ID_QUOTA.to_string());
    }
    if looks_like_invalid_ipa(&lower) {
        return Some(INVALID_IPA.to_string());
    }
    if looks_like_identity_mismatch(text) {
        return Some(IDENTITY_MISMATCH.to_string());
    }
    if looks_like_password_rejection(text) {
        return Some(PASSWORD_REJECTED.to_string());
    }
    if looks_like_anisette(&lower) {
        return Some(ANISETTE_UNAVAILABLE.to_string());
    }
    if looks_like_developer_mode(&lower) {
        return Some(DEVELOPER_MODE_OFF.to_string());
    }
    if looks_like_pairing_or_trust(&lower) {
        return Some(NOT_PAIRED_OR_TRUSTED.to_string());
    }
    // Device install errors such as "Application verification failed" contain
    // "verification"; match those before the 2FA bucket.
    if looks_like_profile_missing_device(&lower) {
        return Some(PROFILE_MISSING_DEVICE.to_string());
    }
    if looks_like_install_reject(&lower) {
        return Some(INSTALL_REJECTED.to_string());
    }
    if looks_like_verification(&lower) {
        return Some(verification_failed("install"));
    }
    if looks_like_usbmuxd(&lower) {
        return Some(USBMUXD_UNREACHABLE.to_string());
    }
    None
}

/// Classify certs-list failures (auth / Anisette / 2FA).
pub fn classify_certs_like(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    if looks_like_identity_mismatch(text) {
        return Some(IDENTITY_MISMATCH.to_string());
    }
    if looks_like_password_rejection(text) {
        return Some(PASSWORD_REJECTED.to_string());
    }
    if looks_like_anisette(&lower) {
        return Some(ANISETTE_UNAVAILABLE.to_string());
    }
    if looks_like_verification(&lower) {
        return Some(verification_failed("certs"));
    }
    None
}

/// Apple GSA -29004: refused the Anisette Mac identity, not the password.
pub fn looks_like_identity_mismatch(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("-29004")
        || lower.contains("environment mismatch")
        || lower.starts_with("apple rejected this device identity")
}

/// Apple GSA HTTP 503 / Service Temporarily Unavailable on GsService2.
pub fn looks_like_gsa_unavailable(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    if lower.contains("service temporarily unavailable") {
        return true;
    }
    lower.contains("503")
        && (lower.contains("grandslam")
            || lower.contains("gsa.apple.com")
            || lower.contains("http status"))
}

/// Shared with `connect` so password / account rejection wording stays one place.
pub fn looks_like_password_rejection(message: &str) -> bool {
    if looks_like_identity_mismatch(message) {
        return false;
    }
    let lower = message.to_ascii_lowercase();
    lower.contains("password") || lower.contains("account rejected")
}

pub fn looks_like_cert_limit(lower: &str) -> bool {
    lower.contains("7460") || lower.contains("maximum number of certificates")
}

pub fn looks_like_app_id_quota(lower: &str) -> bool {
    (lower.contains("app id") || lower.contains("appid"))
        && (lower.contains("limit")
            || lower.contains("maximum")
            || lower.contains("exceeded")
            || lower.contains("every 7 days")
            || lower.contains("7 days"))
}

pub fn looks_like_invalid_ipa(lower: &str) -> bool {
    lower.contains("invalid bundle")
        || lower.contains("failed to open application archive")
        || lower.contains("no payload")
        || (lower.contains("zip") && lower.contains("archive"))
        || (lower.contains("zip") && lower.contains("invalid"))
}

pub fn looks_like_pairing_or_trust(lower: &str) -> bool {
    lower.contains("pair")
        || lower.contains("pairing")
        || lower.contains("trust")
        || lower.contains("lockdown")
        || lower.contains("get_pair_record")
        || lower.contains("pairrecord")
        || lower.contains("user denied")
        || lower.contains("dialog response pending")
}

pub fn looks_like_profile_missing_device(lower: &str) -> bool {
    lower.contains("0xe8008015")
        || lower.contains("valid provisioning profile for this executable was not found")
}

pub fn looks_like_developer_mode(lower: &str) -> bool {
    lower.contains("developer mode")
}

pub fn looks_like_install_reject(lower: &str) -> bool {
    lower.contains("entitlement")
        || lower.contains("provision")
        || lower.contains("applicationverificationfailed")
        || lower.contains("application verification failed")
        || lower.contains("invalid code signature")
        || lower.contains("mismatched application identifier")
        || (lower.contains("installation")
            && (lower.contains("denied") || lower.contains("reject")))
}

pub fn looks_like_usbmuxd(lower: &str) -> bool {
    lower.contains("usbmuxd") || lower.contains("connection refused")
}

pub fn looks_like_anisette(lower: &str) -> bool {
    lower.contains("anisette")
}

pub fn looks_like_verification(lower: &str) -> bool {
    // Do not match a bare "verification": iOS install failures say
    // "Application verification failed", which is a device/profile error.
    lower.contains("2fa") || lower.contains("verification code")
}

/// Log the user line at `error` and the raw library text at `debug`.
pub fn map_classified(
    detail: impl std::fmt::Display,
    classify: impl FnOnce(&str) -> String,
    debug_label: &str,
) -> anyhow::Error {
    let detail = detail.to_string();
    let message = classify(&detail);
    log::error!("{message}");
    log::debug!("{debug_label}: {detail}");
    anyhow::anyhow!(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_usbmuxd() {
        let message = classify_install_like("usbmuxd connection refused").unwrap();
        assert_eq!(message, USBMUXD_UNREACHABLE);
        assert!(
            message.contains("cable") || message.contains("trust"),
            "{message}"
        );
    }

    #[test]
    fn table_pairing() {
        let message =
            classify_install_like("Failed to get device pairing file: UserDeniedPairing").unwrap();
        assert_eq!(message, NOT_PAIRED_OR_TRUSTED);
        assert!(!message.contains("UserDeniedPairing"), "{message}");
    }

    #[test]
    fn table_cert_limit() {
        let message =
            classify_sign_like("Developer error 7460: Maximum number of certificates reached")
                .unwrap();
        assert_eq!(message, CERT_LIMIT_REFUSED);
        assert!(message.contains("not revoked"), "{message}");
        assert!(message.contains("invalidate"), "{message}");
    }

    #[test]
    fn table_app_id_quota() {
        let samples = [
            "Your maximum App ID limit has been reached. You may create up to 10 App IDs every 7 days.",
            "Unable to add App ID because the '10' App ID limit in '7' days has been exceeded",
            "Developer error: AppId limit exceeded",
        ];
        for sample in samples {
            let message = classify_sign_like(sample).expect(sample);
            assert_eq!(message, APP_ID_QUOTA, "{sample}");
            assert!(message.contains("free-account"), "{message}");
            assert!(message.contains("week"), "{message}");
        }
    }

    #[test]
    fn table_install_reject() {
        let message = classify_install_like(
            "InstallationProxy error: entitlement com.apple.push not allowed",
        )
        .unwrap();
        assert_eq!(message, INSTALL_REJECTED);
        assert!(message.contains("entitlements"), "{message}");
        assert!(message.contains("free-signing"), "{message}");
    }

    #[test]
    fn table_password_and_2fa() {
        assert_eq!(
            classify_sign_like("account rejected by Apple").as_deref(),
            Some(PASSWORD_REJECTED)
        );
        let mismatch = classify_sign_like(
            "Auth error -29004: This action could not be completed due to possible environment mismatch.",
        )
        .unwrap();
        assert_eq!(mismatch, IDENTITY_MISMATCH);
        assert!(!looks_like_password_rejection(&mismatch));
        assert!(!looks_like_password_rejection(
            "Apple ID password or account rejected: This action could not be completed due to possible environment mismatch."
        ));
        assert_eq!(
            classify_install_like("2FA verification failed"),
            Some(verification_failed("install"))
        );
        let device_verify = classify_install_like(
            "Application verification failed: Failed to verify code signature of \
/var/installd/Library/Caches/com.apple.mobile.installd.staging/temp.q8MfD7/extracted/demo.app \
: 0xe8008015 (A valid provisioning profile for this executable was not found.)",
        )
        .unwrap();
        assert_eq!(device_verify, PROFILE_MISSING_DEVICE);
        assert!(
            !device_verify.contains("verification code"),
            "{device_verify}"
        );
        assert_eq!(
            classify_install_like("Developer mode is not enabled").as_deref(),
            Some(DEVELOPER_MODE_OFF)
        );
        assert_eq!(
            classify_certs_like("verification code incorrect"),
            Some(verification_failed("certs"))
        );
    }

    #[test]
    fn table_gsa_unavailable() {
        let sample = "HTTP status server error (503 Service Temporarily Unavailable) \
for url (https://gsa.apple.com/grandslam/GsService2)";
        assert!(looks_like_gsa_unavailable(sample));
        assert!(!looks_like_identity_mismatch(sample));
        assert!(!looks_like_password_rejection(sample));
    }

    #[test]
    fn invalid_ipa_labeled() {
        let message =
            classify_sign_like("Failed to open application archive: invalid Zip archive").unwrap();
        assert_eq!(message, INVALID_IPA);
    }

    #[test]
    fn user_messages_omit_raw_library_noise() {
        let message = classify_certs_like("anisette timeout while fetching").unwrap();
        assert_eq!(message, ANISETTE_UNAVAILABLE);
        assert!(!message.contains("timeout"), "{message}");
    }

    #[test]
    fn warned_error_is_detected() {
        let err = warned(NOT_LOGGED_IN);
        assert!(already_warned(&err));
        assert_eq!(err.to_string(), NOT_LOGGED_IN);
        assert!(!already_warned(&anyhow::anyhow!("other")));
    }
}
