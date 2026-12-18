//! Sign an IPA with the logged-in Apple ID, then install it over USB.
//!
//! Optional `--bundle-id` / `--name` are applied before signing, including when
//! install is skipped because no USB device is selected.
//!
//! Signing runs first (same portal path as `sign`). Without `--udid`, exactly
//! one USB device is required. With `--udid`, that device must currently be
//! USB. If the USB check fails after a successful sign, the signed `.app` is
//! kept under `$MUXDROME_HOME/work/` like `sign`.
//! When a USB device is present, its UDID is registered on the developer team
//! and the IPA is signed again so the provisioning profile includes that device.
//! After a successful install the temporary signed bundle is deleted.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{anyhow, bail, Result};
use isideload::anisette::remote_v3::ANISETTE_STATE_KEY;
use isideload::dev::developer_session::DeveloperSession;
use isideload::dev::devices::DevicesApi;
use isideload::dev::teams::{DeveloperTeam, TeamsApi};
use isideload::sideload::builder::{
    ExtensionsBehavior, ExtensionsBehaviorSelection, MaxCertsBehavior,
};
use isideload::sideload::install::install_app;
use isideload::sideload::sideloader::Sideloader;
use isideload::sideload::{SideloaderBuilder, TeamSelection};
use isideload::util::callbacks::ExtensionsBehaviorCallbackBox;
use isideload::util::device::IdeviceInfo;

use crate::config;
use crate::credentials;
use crate::devices;
use crate::errors;
use crate::interact::Interact;
use crate::login;
use crate::overrides::{self, AppOverrides};
use crate::sign::{self, MACHINE_NAME};
use crate::vault::VaultStorage;

const TRUST_HINT: &str = "on the iPhone: Settings → General → VPN & Device Management \
→ trust the developer certificate, then open the app";

/// Result of `install`. A USB skip after a successful sign is still success (CLI exit 0).
#[derive(Debug)]
pub enum InstallOutcome {
    Installed,
    Skipped { reason: String, kept: PathBuf },
}

pub async fn run(
    ipa: PathBuf,
    mut overrides: AppOverrides,
    udid: Option<String>,
    io: Arc<dyn Interact>,
) -> Result<InstallOutcome> {
    if !ipa.exists() {
        bail!("IPA not found: {}", ipa.display());
    }
    if !ipa.is_file() {
        bail!("IPA path is not a file: {}", ipa.display());
    }
    overrides.validate()?;
    let udid = match udid.as_deref() {
        Some(value) => Some(devices::validate_udid(value)?),
        None => None,
    };

    let (path, cfg) = config::load()?;
    log::info!("config path {}", path.display());

    let email = login::choose_existing_account(&path, &cfg, io.as_ref())?;
    log::info!("using apple_id {email}");

    let password_key = credentials::password_key(&email);
    let cert_key = credentials::cert_key(&email);
    VaultStorage::muxdrome().warmup(&[
        password_key.as_str(),
        ANISETTE_STATE_KEY,
        cert_key.as_str(),
    ])?;

    let Some(password) = credentials::load_password(&email)? else {
        log::warn!("⚠ {}", errors::NOT_LOGGED_IN);
        return Err(errors::warned(errors::NOT_LOGGED_IN));
    };
    log::info!("using keychain password for {email}");

    let Some(anisette_url) = cfg.anisette_url.filter(|value| !value.is_empty()) else {
        bail!("anisette_url is not set; run muxdrome connect first");
    };
    let anisette_provider = cfg.anisette.unwrap_or(config::Anisette::RemoteV3);
    log::info!("anisette_provider {anisette_provider}");
    log::info!("using anisette_url {anisette_url}");

    let mut account = match login::attempt_login(&email, &anisette_url, &password, io.clone()).await
    {
        Ok(account) => account,
        Err(err) if login::looks_like_password_rejection(&err) => {
            log::error!("{err}");
            let _ = credentials::delete_password(&email);
            bail!("keychain password rejected; run muxdrome connect again");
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

    // Session is moved into the sideloader; keep a clone for device registration.
    let mut register_session = session.clone();
    let prepared = overrides::prepare_ipa(&ipa, &overrides)?;
    let ipa_path = prepared.path.clone();

    let io_certs = io.clone();
    let mut sideloader =
        SideloaderBuilder::<_, ExtensionsBehaviorCallbackBox>::new(session, email.clone())
            .team_selection(TeamSelection::First)
            .max_certs_behavior(MaxCertsBehavior::Prompt(move |certs| {
                let io_certs = io_certs.clone();
                async move { io_certs.max_certs(certs) }
            }))
            .extensions_behavior(ExtensionsBehaviorSelection::Fixed(
                ExtensionsBehavior::RegisterAll,
            ))
            .storage(Box::new(VaultStorage::muxdrome()))
            .machine_name(MACHINE_NAME.to_string())
            .delete_app_after_install(false)
            .build();

    log::info!("signing {}", ipa.display());
    let (signed_temp, _special) = sign_ipa(&mut sideloader, ipa_path.clone(), team.clone()).await?;

    match udid.as_deref() {
        Some(id) => log::info!("looking for USB device {id} to install"),
        None => log::info!("looking for exactly one USB device to install"),
    }
    let provider = match devices::usb_install_provider("muxdrome", udid.as_deref()).await {
        Ok(provider) => provider,
        Err(err) => {
            // Sign succeeded; missing/ambiguous USB is a soft skip (exit 0), not a hard failure.
            let kept = keep_signed_in_work(&signed_temp)?;
            log::debug!("usb device select: {}", err.detail);
            io.warn_install_skipped(&err.message, &kept);
            return Ok(InstallOutcome::Skipped {
                reason: err.message,
                kept,
            });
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
    log::info!("device name {} udid {}", device_info.name, device_info.udid);

    // Free-account team profiles only list UDIDs already registered on the team.
    // Signing before the USB check leaves whichever devices were registered last
    // time; install then fails with 0xe8008015 if this iPhone is missing.
    log::info!(
        "registering device {} on the developer team",
        device_info.udid
    );
    if let Err(err) = register_session
        .ensure_device_registered(&team, &device_info.name, &device_info.udid, None)
        .await
    {
        let kept = keep_signed_in_work(&signed_temp)?;
        log::info!("signed app kept at {}", kept.display());
        return Err(map_install_error(err));
    }

    log::info!(
        "re-signing so the provisioning profile includes {}",
        device_info.udid
    );
    let (device_signed, _) = match sign_ipa(&mut sideloader, ipa_path, team).await {
        Ok(signed) => signed,
        Err(err) => {
            let kept = keep_signed_in_work(&signed_temp)?;
            log::info!("signed app kept at {}", kept.display());
            return Err(err);
        }
    };
    if signed_temp != device_signed {
        let _ = std::fs::remove_dir_all(&signed_temp);
    }

    log::info!("installing to USB device {}", device_info.udid);
    if let Err(err) = install_app(&provider, &device_signed, |_| {}).await {
        let kept = keep_signed_in_work(&device_signed)?;
        log::info!("signed app kept at {}", kept.display());
        return Err(map_install_error(err));
    }
    if let Err(err) = std::fs::remove_dir_all(&device_signed) {
        log::warn!(
            "failed to remove temporary signed app {}: {err}",
            device_signed.display()
        );
    }

    log::info!("install complete");
    log::info!("{TRUST_HINT}");
    Ok(InstallOutcome::Installed)
}

async fn sign_ipa(
    sideloader: &mut Sideloader<
        impl isideload::util::callbacks::MaxCertsCallback,
        ExtensionsBehaviorCallbackBox,
    >,
    ipa: PathBuf,
    team: DeveloperTeam,
) -> Result<(
    PathBuf,
    Option<isideload::sideload::application::SpecialApp>,
)> {
    sideloader
        .sign_app(
            ipa,
            Some(team),
            false,
            None::<fn(f32) -> std::future::Ready<()>>,
            None,
            None,
        )
        .await
        .map_err(map_install_error)
}

fn keep_signed_in_work(signed_temp: &std::path::Path) -> Result<PathBuf> {
    let work = config::work_dir()?;
    std::fs::create_dir_all(&work)
        .map_err(|err| anyhow!("failed to create work directory {}: {err}", work.display()))?;
    let dest = sign::place_signed_app(signed_temp, &work)?;
    if signed_temp != dest {
        let _ = std::fs::remove_dir_all(signed_temp);
    }
    Ok(dest)
}

fn map_install_error(err: impl std::fmt::Display) -> anyhow::Error {
    errors::map_classified(err, classify_install_error, "install detail")
}

fn classify_install_error(text: &str) -> String {
    if let Some(message) = errors::classify_install_like(text) {
        return message;
    }
    let sign_message = sign::classify_sign_error(text);
    if sign_message != "signing failed" {
        return sign_message;
    }
    "install failed".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::{INSTALL_REJECTED, INVALID_IPA, NOT_PAIRED_OR_TRUSTED};

    #[test]
    fn pairing_errors_point_to_trust() {
        let message =
            classify_install_error("Failed to get device pairing file: UserDeniedPairing");
        assert_eq!(message, NOT_PAIRED_OR_TRUSTED);
        assert!(!message.contains("UserDeniedPairing"), "{message}");
    }

    #[test]
    fn entitlement_reject_is_labeled() {
        let message = classify_install_error(
            "InstallationProxy error: entitlement com.apple.push not allowed",
        );
        assert_eq!(message, INSTALL_REJECTED);
    }

    #[test]
    fn invalid_ipa_is_labeled() {
        let message =
            classify_install_error("Failed to open application archive: invalid Zip archive");
        assert_eq!(message, INVALID_IPA);
    }

    #[test]
    fn no_usb_message_is_stable() {
        assert!(devices::NO_USB.contains("USB"));
        assert!(devices::MANY_USB.contains("multiple"));
    }
}
