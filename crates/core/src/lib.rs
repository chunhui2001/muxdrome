//! Shared muxdrome library: config, keychain, connect, sign, install.
//!
//! CLI and GUI call this crate. Terminal / dialog I/O is injected
//! through [`Interact`]; this crate does not read stdin or print prompts.

mod certs;
mod config;
mod credentials;
mod devices;
mod doctor;
mod errors;
mod install;
mod interact;
mod login;
mod logout;
mod overrides;
mod progress;
mod refresh;
mod sign;
mod style;
mod team_devices;
mod vault;

use anyhow::{anyhow, Result};

pub use certs::{
    list_certs, revoke as revoke_certs, revoke_cert_by_serial, run as certs, CertificateInfo,
};
pub use config::{
    config_path, config_root, doctor_report, inspect as inspect_config, load, set_anisette_url,
    set_anisette_urls, set_current_account, work_dir, Anisette, Config, InspectedConfig,
};
pub use credentials::{cert_key, delete_password, load_password, password_key, save_password};
pub use devices::{
    install_target, list as list_devices, report as devices, select_install_target, validate_udid,
    DeviceError, DeviceLink, InstallTarget, ListedDevice, MANY_NETWORK, MANY_USB, NO_DEVICE,
    UNREACHABLE,
};
pub use doctor::{
    run as doctor, snapshot as doctor_snapshot,
    snapshot_without_keychain as doctor_snapshot_without_keychain, DoctorSnapshot, KeychainSession,
};
pub use errors::{
    already_warned, classify_certs_like, classify_install_like, classify_sign_like,
    looks_like_identity_mismatch, looks_like_password_rejection, verification_failed,
    ANISETTE_UNAVAILABLE, APP_ID_QUOTA, CERT_LIMIT_REFUSED, DEVELOPER_MODE_OFF, GSA_UNAVAILABLE,
    IDENTITY_MISMATCH, INSTALL_REJECTED, INVALID_IPA, NOT_LOGGED_IN, NOT_PAIRED_OR_TRUSTED,
    PASSWORD_REJECTED, PROFILE_MISSING_DEVICE, USBMUXD_UNREACHABLE,
};
pub use install::{inspect_ipa, run as install, IpaInspection, NOT_SIGNED};
pub use interact::{
    normalize_anisette_url, parse_existing_account_choice, parse_revoke_selection,
    text_choose_connect_account, text_choose_existing_account, Interact, LogoutChoice,
};
pub use isideload::auth::apple_account::{TwoFactorCallbackParams, TwoFactorCallbackResponse};
pub use isideload::dev::certificates::DevelopmentCertificate;
pub use login::{
    attempt_login, probe_anisette_url, run as connect, suggested_anisette_urls, two_factor_prompt,
    two_factor_wait_message,
};
pub use logout::{clear_account, logout_all, logout_one, run as quit, LogoutTarget};
pub use overrides::AppOverrides;
pub use progress::{
    no_progress, InstallStage, PercentThrottle, Progress, ProgressCallback, SignStage,
};
pub use refresh::{list_apps as list_installed_apps, run as refresh, InstalledApp};
pub use rootcause::Report;
pub use sign::{max_certs_prompt, run as sign, run_with_output as sign_with_output};
pub use team_devices::run as team_devices;
pub use vault::{VaultStorage, KEYCHAIN_SERVICE};

/// Pinned `isideload` / `idevice` versions reported by `doctor`.
pub fn isideload_version() -> &'static str {
    env!("MUXDROME_ISIDELOAD_VERSION")
}

pub fn idevice_version() -> &'static str {
    env!("MUXDROME_IDEVICE_VERSION")
}

/// Install the rustls ring provider and run `isideload::init`.
///
/// Call once at process start, before any HTTPS (login / Anisette).
pub fn init_runtime() -> Result<()> {
    // reqwest is built with rustls-no-provider; HTTPS (login / Anisette) needs this first.
    // Prefer ring to match isideload; aws-lc is intentionally not pulled in here.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    provider
        .install_default()
        .map_err(|_| anyhow!("failed to install rustls crypto provider"))?;
    isideload::init().map_err(|err| anyhow!("isideload init failed: {err}"))
}
