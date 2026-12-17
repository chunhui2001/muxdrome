//! Sign an IPA with the logged-in Apple ID, then install it over USB.
//!
//! Signing runs first (same portal path as `sign`). Exactly one USB device is
//! required only when installing. If the USB check fails after a successful
//! sign, the signed `.app` is kept under `$MUXDROME_HOME/work/` like `sign`.
//! After a successful install the temporary signed bundle is deleted.

use std::path::PathBuf;

use anyhow::{anyhow, bail, Result};
use isideload::anisette::remote_v3::ANISETTE_STATE_KEY;
use isideload::dev::developer_session::DeveloperSession;
use isideload::dev::teams::TeamsApi;
use isideload::sideload::builder::{
    ExtensionsBehavior, ExtensionsBehaviorSelection, MaxCertsBehavior,
};
use isideload::sideload::install::install_app;
use isideload::sideload::{SideloaderBuilder, TeamSelection};
use isideload::util::callbacks::ExtensionsBehaviorCallbackBox;
use isideload::util::device::IdeviceInfo;

use crate::config;
use crate::credentials;
use crate::devices;
use crate::login;
use crate::sign::{self, CERT_LIMIT_REFUSED, MACHINE_NAME, NOT_LOGGED_IN};
use crate::vault::VaultStorage;

const TRUST_HINT: &str = "on the iPhone: Settings → General → VPN & Device Management \
→ trust the developer certificate, then open the app";

pub async fn run(ipa: PathBuf) -> Result<()> {
    if !ipa.exists() {
        bail!("IPA not found: {}", ipa.display());
    }
    if !ipa.is_file() {
        bail!("IPA path is not a file: {}", ipa.display());
    }

    let (path, cfg) = config::load()?;
    log::info!("config path {}", path.display());

    let email = login::choose_existing_account(&path, &cfg)?;
    log::info!("using apple_id {email}");

    let password_key = credentials::password_key(&email);
    let cert_key = credentials::cert_key(&email);
    VaultStorage::muxdrome().warmup(&[
        password_key.as_str(),
        ANISETTE_STATE_KEY,
        cert_key.as_str(),
    ])?;

    let Some(password) = credentials::load_password(&email)? else {
        bail!("{NOT_LOGGED_IN}");
    };
    log::info!("using keychain password for {email}");

    let Some(anisette_url) = cfg.anisette_url.filter(|value| !value.is_empty()) else {
        bail!("anisette_url is not set; run muxdrome login first");
    };
    let anisette_provider = cfg.anisette.unwrap_or(config::Anisette::RemoteV3);
    log::info!("anisette_provider {anisette_provider}");
    log::info!("using anisette_url {anisette_url}");

    let mut account = match login::attempt_login(&email, &anisette_url, &password).await {
        Ok(account) => account,
        Err(err) if login::looks_like_password_rejection(&err) => {
            log::error!("{err}");
            let _ = credentials::delete_password(&email);
            bail!("keychain password rejected; run muxdrome login again");
        }
        Err(err) => {
            log::error!("{err}");
            bail!("{err}");
        }
    };
    drop(password);

    let mut session = DeveloperSession::from_account(&mut account)
        .await
        .map_err(map_install_error)?;

    let teams = session.list_teams().await.map_err(map_install_error)?;
    let team = teams
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("no developer teams available for {email}"))?;
    let team_name = team.name.as_deref().unwrap_or("unnamed");
    log::info!("team {team_name} id {}", team.team_id);

    let mut sideloader = SideloaderBuilder::<_, ExtensionsBehaviorCallbackBox>::new(
        session,
        email.clone(),
    )
    .team_selection(TeamSelection::First)
    .max_certs_behavior(MaxCertsBehavior::Prompt(sign::max_certs_prompt))
    .extensions_behavior(ExtensionsBehaviorSelection::Fixed(
        ExtensionsBehavior::RegisterAll,
    ))
    .storage(Box::new(VaultStorage::muxdrome()))
    .machine_name(MACHINE_NAME.to_string())
    .delete_app_after_install(false)
    .build();

    log::info!("signing {}", ipa.display());
    let (signed_temp, _special) = sideloader
        .sign_app(
            ipa,
            Some(team),
            false,
            None::<fn(f32) -> std::future::Ready<()>>,
            None,
            None,
        )
        .await
        .map_err(map_install_error)?;

    log::info!("looking for exactly one USB device to install");
    let provider = match devices::exactly_one_usb_provider("muxdrome").await {
        Ok(provider) => provider,
        Err(err) => {
            // Sign succeeded; missing/ambiguous USB is a soft skip (exit 0), not a hard failure.
            let kept = keep_signed_in_work(&signed_temp)?;
            log::debug!("usb device select: {}", err.detail);
            warn_install_skipped(err.message, &kept);
            return Ok(());
        }
    };

    let device_info = match IdeviceInfo::from_device(&provider).await {
        Ok(info) => info,
        Err(err) => {
            let kept = keep_signed_in_work(&signed_temp)?;
            log::info!("signed app kept at {}", kept.display());
            return Err(map_install_error(err));
        }
    };
    log::info!(
        "device name {} udid {}",
        device_info.name,
        device_info.udid
    );

    log::info!("installing to USB device {}", device_info.udid);
    let install_result = install_app(&provider, &signed_temp, |_| {}).await;
    if let Err(err) = std::fs::remove_dir_all(&signed_temp) {
        log::warn!(
            "failed to remove temporary signed app {}: {err}",
            signed_temp.display()
        );
    }
    install_result.map_err(map_install_error)?;

    log::info!("install complete");
    log::info!("{TRUST_HINT}");
    Ok(())
}

fn keep_signed_in_work(signed_temp: &std::path::Path) -> Result<PathBuf> {
    let work = config::work_dir()?;
    std::fs::create_dir_all(&work).map_err(|err| {
        anyhow!("failed to create work directory {}: {err}", work.display())
    })?;
    let dest = sign::place_signed_app(signed_temp, &work)?;
    if signed_temp != dest {
        let _ = std::fs::remove_dir_all(signed_temp);
    }
    Ok(dest)
}

/// Soft-skip after a successful sign: yellow warning on stderr, process exit stays 0.
fn warn_install_skipped(reason: &str, kept: &std::path::Path) {
    const RESET: &str = "\x1b[0m";
    const BOLD: &str = "\x1b[1m";
    const YELLOW: &str = "\x1b[33m";
    eprintln!("{YELLOW}{BOLD}⚠ {reason}{RESET}");
    eprintln!("{YELLOW}⚠ signed app kept at {}{RESET}", kept.display());
    eprintln!(
        "{YELLOW}⚠ connect exactly one USB device and run install again, or use the signed app{RESET}"
    );
}

fn map_install_error(err: impl std::fmt::Display) -> anyhow::Error {
    let detail = err.to_string();
    let message = classify_install_error(&detail);
    log::error!("{message}");
    log::debug!("install detail: {detail}");
    anyhow!(message)
}

fn classify_install_error(text: &str) -> String {
    let lower = text.to_ascii_lowercase();

    if lower.contains("7460") || lower.contains("maximum number of certificates") {
        return CERT_LIMIT_REFUSED.to_string();
    }
    if lower.contains("invalid bundle")
        || lower.contains("failed to open application archive")
        || lower.contains("no payload")
        || (lower.contains("zip") && lower.contains("archive"))
    {
        return "invalid IPA: package is not a readable iOS app archive".to_string();
    }
    if login::looks_like_password_rejection(text) {
        return "Apple ID password or account rejected; run muxdrome login again".to_string();
    }
    if lower.contains("anisette") {
        return "Anisette is unavailable; check anisette_url and try again".to_string();
    }
    if lower.contains("2fa") || lower.contains("verification") {
        return "verification code failed; run muxdrome install again".to_string();
    }
    if looks_like_pairing_or_trust(&lower) {
        return "device is not paired or not trusted; unlock the iPhone and tap Trust, \
or open Settings → General → VPN & Device Management"
            .to_string();
    }
    if looks_like_install_reject(&lower) {
        return "install rejected by iOS (entitlements or provisioning out of free-signing scope); \
check the app capabilities, not a generic install failure"
            .to_string();
    }
    if lower.contains("usbmuxd") || lower.contains("connection refused") {
        return devices::UNREACHABLE.to_string();
    }
    let sign_message = sign::classify_sign_error(text);
    if sign_message != "signing failed" {
        return sign_message;
    }
    "install failed".to_string()
}

fn looks_like_pairing_or_trust(lower: &str) -> bool {
    lower.contains("pair")
        || lower.contains("pairing")
        || lower.contains("trust")
        || lower.contains("lockdown")
        || lower.contains("get_pair_record")
        || lower.contains("pairrecord")
        || lower.contains("user denied")
        || lower.contains("dialog response pending")
}

fn looks_like_install_reject(lower: &str) -> bool {
    lower.contains("entitlement")
        || lower.contains("provision")
        || lower.contains("applicationverificationfailed")
        || lower.contains("invalid code signature")
        || lower.contains("mismatched application identifier")
        || (lower.contains("installation")
            && (lower.contains("denied") || lower.contains("reject")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_errors_point_to_trust() {
        let message = classify_install_error("Failed to get device pairing file: UserDeniedPairing");
        assert!(message.contains("paired") || message.contains("Trust"), "{message}");
        assert!(!message.contains("UserDeniedPairing"), "{message}");
    }

    #[test]
    fn entitlement_reject_is_labeled() {
        let message = classify_install_error(
            "InstallationProxy error: entitlement com.apple.push not allowed",
        );
        assert!(message.contains("entitlements"), "{message}");
        assert!(message.contains("free-signing"), "{message}");
    }

    #[test]
    fn invalid_ipa_is_labeled() {
        let message =
            classify_install_error("Failed to open application archive: invalid Zip archive");
        assert!(message.contains("invalid IPA"), "{message}");
    }

    #[test]
    fn no_usb_message_is_stable() {
        assert!(devices::NO_USB.contains("USB"));
        assert!(devices::MANY_USB.contains("multiple"));
    }
}
