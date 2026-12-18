//! List user apps on a USB device and refresh (re-sign + reinstall) one by bundle ID.
//!
//! iOS does not expose a reliable way over USB to pull a full signed `.app` bundle
//! back off an unjailbroken device. `refresh <bundle-id>` therefore re-signs from
//! `--ipa <path>` or a matching `.ipa` already stored in `$MUXDROME_HOME/work/`,
//! after verifying that `<bundle-id>` is installed on the target USB device and
//! matches the IPA's `CFBundleIdentifier`.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{anyhow, bail, Result};
use idevice::services::installation_proxy::InstallationProxyClient;
use idevice::IdeviceService;
use isideload::util::device::IdeviceInfo;
use unicode_width::UnicodeWidthStr;
use zip::ZipArchive;

use crate::config;
use crate::devices;
use crate::errors;
use crate::install;
use crate::interact::Interact;
use crate::overrides::AppOverrides;
use crate::progress::ProgressCallback;
use crate::sign;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub bundle_id: String,
    pub name: String,
    pub version: String,
}

/// List user apps installed on the selected USB device.
pub async fn list_apps(udid: Option<&str>) -> Result<(IdeviceInfo, Vec<InstalledApp>)> {
    let udid = match udid {
        Some(value) => Some(devices::validate_udid(value)?),
        None => None,
    };
    match udid.as_deref() {
        Some(id) => log::info!("looking for USB device {id} to list installed apps"),
        None => log::info!("looking for exactly one USB device to list installed apps"),
    }
    let provider = match devices::usb_install_provider("muxdrome", udid.as_deref()).await {
        Ok(provider) => provider,
        Err(err) => {
            log::debug!("usb device select: {}", err.detail);
            bail!("{}", err.message);
        }
    };

    let device_info = IdeviceInfo::from_device(&provider)
        .await
        .map_err(map_refresh_error)?;
    log::info!("device name {} udid {}", device_info.name, device_info.udid);

    let mut client = InstallationProxyClient::connect(&provider)
        .await
        .map_err(map_refresh_error)?;
    let raw = client
        .get_apps(Some("User"), None)
        .await
        .map_err(map_refresh_error)?;

    Ok((device_info, parse_installed_apps(raw)))
}

/// Run `muxdrome refresh [bundle-id] [--ipa <path>] [--udid <udid>]`.
///
/// - Without `bundle_id`: list user apps on the selected USB device (no re-signing).
/// - With `bundle_id`: verify the app is installed on the selected USB device,
///   locate a matching IPA (`--ipa` or `$MUXDROME_HOME/work/`), re-sign, and reinstall.
pub async fn run(
    bundle_id: Option<String>,
    ipa: Option<PathBuf>,
    udid: Option<String>,
    io: Arc<dyn Interact>,
    progress: ProgressCallback,
) -> Result<()> {
    let (device_info, apps) = list_apps(udid.as_deref()).await?;

    let Some(target_bundle_id) = bundle_id else {
        if apps.is_empty() {
            log::info!("no user apps installed on {}", device_info.udid);
        } else {
            let table = format_apps_table(&apps);
            log::info!(
                "{} user app(s) on {} (pass BUNDLE ID to refresh):\n{table}",
                apps.len(),
                device_info.udid
            );
        }
        return Ok(());
    };

    let target_bundle_id = target_bundle_id.trim().to_string();
    if target_bundle_id.is_empty() {
        bail!("bundle ID must not be empty");
    }

    let Some(installed) = apps.iter().find(|app| app.bundle_id == target_bundle_id) else {
        bail!(
            "app {target_bundle_id} is not installed on device {}; run muxdrome refresh to list installed apps",
            device_info.udid
        );
    };
    log::info!(
        "refreshing {} ({}) on USB device {}",
        installed.bundle_id,
        installed.name,
        device_info.udid
    );

    let source_ipa = resolve_source_ipa(&target_bundle_id, ipa.as_deref())?;
    log::info!("using source IPA {}", source_ipa.display());

    let signed_ipa = sign::run_with_output(
        source_ipa,
        AppOverrides::default(),
        Some(device_info.udid.clone()),
        io,
        progress.clone(),
    )
    .await?;

    install::run(signed_ipa, Some(device_info.udid), progress).await
}

fn resolve_source_ipa(target_bundle_id: &str, explicit_ipa: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit_ipa {
        if !path.exists() {
            bail!("IPA not found: {}", path.display());
        }
        if !path.is_file() {
            bail!("IPA path is not a file: {}", path.display());
        }
        let ipa_bundle_id = read_ipa_bundle_id(path)?;
        if !bundle_id_matches(&ipa_bundle_id, target_bundle_id) {
            bail!(
                "IPA bundle ID ({ipa_bundle_id}) does not match target app ({target_bundle_id}); \
refusing to install a different app"
            );
        }
        return Ok(path.to_path_buf());
    }

    let work = config::work_dir()?;
    if let Some(found) = find_work_ipa_for_bundle_id(&work, target_bundle_id) {
        return Ok(found);
    }

    bail!(
        "no matching IPA for {target_bundle_id} found in {}; \
pass --ipa <path> to specify the source IPA",
        work.display()
    );
}

fn find_work_ipa_for_bundle_id(work_dir: &Path, target_bundle_id: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(work_dir).ok()?;
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_ipa = path.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ipa"));
        if !is_ipa {
            continue;
        }
        let Ok(ipa_bundle_id) = read_ipa_bundle_id(&path) else {
            continue;
        };
        if bundle_id_matches(&ipa_bundle_id, target_bundle_id) {
            let modified = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            candidates.push((modified, path));
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().next().map(|(_, path)| path)
}

/// True when `ipa_bundle_id` is either identical to `target_bundle_id` or is its base ID
/// before the `.TEAM_ID` suffix (e.g. `com.example.app` matches `com.example.app.Y2N8B86PXV`).
pub fn bundle_id_matches(ipa_bundle_id: &str, target_bundle_id: &str) -> bool {
    if ipa_bundle_id == target_bundle_id {
        return true;
    }
    let Some(suffix) = target_bundle_id.strip_prefix(ipa_bundle_id) else {
        return false;
    };
    let Some(team) = suffix.strip_prefix('.') else {
        return false;
    };
    !team.is_empty() && !team.contains('.')
}

fn read_ipa_bundle_id(ipa: &Path) -> Result<String> {
    let file =
        File::open(ipa).map_err(|err| anyhow!("failed to open IPA {}: {err}", ipa.display()))?;
    let mut archive = ZipArchive::new(file).map_err(|_| anyhow!("{}", errors::INVALID_IPA))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|_| anyhow!("{}", errors::INVALID_IPA))?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let parts: Vec<_> = rel
            .components()
            .filter_map(|c| c.as_os_str().to_str())
            .collect();
        // Match Payload/<Name>.app/Info.plist
        if parts.len() == 3
            && parts[0] == "Payload"
            && parts[1].ends_with(".app")
            && parts[2] == "Info.plist"
        {
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .map_err(|_| anyhow!("{}", errors::INVALID_IPA))?;
            let value: plist::Value =
                plist::from_bytes(&bytes).map_err(|_| anyhow!("{}", errors::INVALID_IPA))?;
            let id = value
                .as_dictionary()
                .and_then(|d| d.get("CFBundleIdentifier"))
                .and_then(plist::Value::as_string)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("{}", errors::INVALID_IPA))?;
            return Ok(id.to_string());
        }
    }
    bail!("{}", errors::INVALID_IPA);
}

fn parse_installed_apps(raw: HashMap<String, plist::Value>) -> Vec<InstalledApp> {
    let mut apps: Vec<InstalledApp> = raw
        .into_iter()
        .map(|(bundle_id, value)| {
            let dict = value.as_dictionary();
            let name = dict
                .and_then(|d| {
                    d.get("CFBundleDisplayName")
                        .or_else(|| d.get("CFBundleName"))
                        .and_then(plist::Value::as_string)
                })
                .unwrap_or("-")
                .to_string();
            let version = dict
                .and_then(|d| {
                    d.get("CFBundleShortVersionString")
                        .or_else(|| d.get("CFBundleVersion"))
                        .and_then(plist::Value::as_string)
                })
                .unwrap_or("-")
                .to_string();
            InstalledApp {
                bundle_id,
                name,
                version,
            }
        })
        .collect();
    apps.sort_by(|a, b| a.bundle_id.cmp(&b.bundle_id));
    apps
}

fn format_apps_table(apps: &[InstalledApp]) -> String {
    let id_w = apps
        .iter()
        .map(|a| a.bundle_id.width())
        .max()
        .unwrap_or(0)
        .max("BUNDLE ID".len());
    let name_w = apps
        .iter()
        .map(|a| a.name.width())
        .max()
        .unwrap_or(0)
        .max("NAME".len());
    let ver_w = apps
        .iter()
        .map(|a| a.version.width())
        .max()
        .unwrap_or(0)
        .max("VERSION".len());

    let mut lines = Vec::with_capacity(apps.len() + 2);
    lines.push(format!(
        "{}  {}  {}",
        pad("BUNDLE ID", id_w),
        pad("NAME", name_w),
        pad("VERSION", ver_w),
    ));
    lines.push(format!(
        "{}  {}  {}",
        "-".repeat(id_w),
        "-".repeat(name_w),
        "-".repeat(ver_w),
    ));
    for app in apps {
        lines.push(format!(
            "{}  {}  {}",
            pad(&app.bundle_id, id_w),
            pad(&app.name, name_w),
            pad(&app.version, ver_w),
        ));
    }
    lines.join("\n")
}

fn pad(text: &str, width: usize) -> String {
    let extra = width.saturating_sub(text.width());
    format!("{text}{}", " ".repeat(extra))
}

fn map_refresh_error(err: impl std::fmt::Display) -> anyhow::Error {
    errors::map_classified(err, classify_refresh_error, "refresh detail")
}

fn classify_refresh_error(text: &str) -> String {
    if let Some(message) = errors::classify_install_like(text) {
        return message;
    }
    "refresh failed".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_id_matches_exact_or_with_team_suffix() {
        assert!(bundle_id_matches(
            "com.anonymous.arko-mobile.Y2N8B86PXV",
            "com.anonymous.arko-mobile.Y2N8B86PXV"
        ));
        assert!(bundle_id_matches(
            "com.anonymous.arko-mobile",
            "com.anonymous.arko-mobile.Y2N8B86PXV"
        ));
        assert!(!bundle_id_matches(
            "com.other.app",
            "com.anonymous.arko-mobile.Y2N8B86PXV"
        ));
        assert!(!bundle_id_matches(
            "com.anonymous.arko",
            "com.anonymous.arko-mobile.Y2N8B86PXV"
        ));
        assert!(!bundle_id_matches(
            "com.anonymous.arko-mobile",
            "com.anonymous.arko-mobile.extra.Y2N8B86PXV"
        ));
    }

    #[test]
    fn apps_table_lists_headers_and_sorted_rows() {
        let apps = vec![InstalledApp {
            bundle_id: "com.example.demo.TEAM123456".to_string(),
            name: "Demo".to_string(),
            version: "1.2.3".to_string(),
        }];
        let table = format_apps_table(&apps);
        assert!(table.contains("BUNDLE ID"));
        assert!(table.contains("NAME"));
        assert!(table.contains("VERSION"));
        assert!(table.contains("com.example.demo.TEAM123456"));
        assert!(table.contains("1.2.3"));
    }
}
