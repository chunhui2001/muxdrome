//! Install an already-signed `.ipa` or `.app` over USB or Wi-Fi (usbmuxd network link).
//!
//! This step does not log in to Apple ID or re-sign the package. If the target
//! package is not signed (missing `_CodeSignature/CodeResources` or
//! `embedded.mobileprovision`), `install` fails and prompts the user to run
//! `muxdrome sign` first.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Result};
use isideload::sideload::install::install_app;
use isideload::util::device::IdeviceInfo;
use zip::ZipArchive;

use crate::devices;
use crate::errors;
use crate::progress::{InstallStage, PercentThrottle, Progress, ProgressCallback};

/// Report install percentages in steps of at least this many points.
const INSTALL_PERCENT_STEP: u8 = 10;

const TRUST_HINT: &str = "on the iPhone: Settings → General → VPN & Device Management \
→ trust the developer certificate, then open the app";

/// Returned when `install` is given an unsigned `.ipa` or `.app`.
pub const NOT_SIGNED: &str =
    "package is not signed; run muxdrome sign <ipa> first, then install the signed .ipa or .app";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IpaInspection {
    pub size_bytes: u64,
    pub signed: bool,
}

/// Read IPA size and signature markers without extracting the archive.
pub fn inspect_ipa(ipa: &Path) -> Result<IpaInspection> {
    let file =
        File::open(ipa).map_err(|err| anyhow!("failed to open IPA {}: {err}", ipa.display()))?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        bail!("{}", errors::INVALID_IPA);
    }

    let size_bytes = metadata.len();
    let mut archive = ZipArchive::new(file).map_err(|_| anyhow!("{}", errors::INVALID_IPA))?;
    let mut apps = HashMap::<String, (bool, bool)>::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|_| anyhow!("{}", errors::INVALID_IPA))?;
        let entry_name = entry
            .name()
            .map_err(|_| anyhow!("{}", errors::INVALID_IPA))?;
        let Some(payload_entry) = entry_name.strip_prefix("Payload/") else {
            continue;
        };
        let Some((app_name, app_entry)) = payload_entry.split_once('/') else {
            continue;
        };
        let is_app = Path::new(app_name)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("app"));
        if !is_app {
            continue;
        }

        let markers = apps
            .entry(format!("Payload/{app_name}"))
            .or_insert((false, false));
        if !entry.is_dir() {
            match app_entry {
                "_CodeSignature/CodeResources" => markers.0 = true,
                "embedded.mobileprovision" => markers.1 = true,
                _ => {}
            }
        }
    }

    let signed = match apps.len() {
        1 => apps
            .values()
            .next()
            .is_some_and(|(code_resources, profile)| *code_resources && *profile),
        _ => bail!("{}", errors::INVALID_IPA),
    };

    Ok(IpaInspection { size_bytes, signed })
}

/// Prepared `.app` directory ready for `install_app`. Temp extracts are removed on drop.
struct PreparedApp {
    app_dir: PathBuf,
    temp_root: Option<PathBuf>,
}

impl Drop for PreparedApp {
    fn drop(&mut self) {
        if let Some(root) = self.temp_root.take() {
            let _ = fs::remove_dir_all(root);
        }
    }
}

pub async fn run(package: PathBuf, udid: Option<String>, progress: ProgressCallback) -> Result<()> {
    if !package.exists() {
        bail!("package not found: {}", package.display());
    }
    let udid = match udid.as_deref() {
        Some(value) => Some(devices::validate_udid(value)?),
        None => None,
    };

    progress(&Progress::InstallStage(InstallStage::Checking));
    log::info!("checking signed package {}", package.display());
    let prepared = prepare_signed_app(&package)?;
    verify_app_signed(&prepared.app_dir)?;

    progress(&Progress::InstallStage(InstallStage::SelectingDevice));
    match udid.as_deref() {
        Some(id) => log::info!("looking for device {id} (USB or network) to install"),
        None => log::info!("looking for one install target (USB first, then network)"),
    }
    let target = match devices::install_target("muxdrome", udid.as_deref()).await {
        Ok(target) => target,
        Err(err) => {
            log::debug!("install target select: {}", err.detail);
            bail!("{}", err.message);
        }
    };
    let provider = &target.provider;

    let device_info = target
        .first_contact(IdeviceInfo::from_device(provider))
        .await?
        .map_err(map_install_error)?;
    log::info!("device name {} udid {}", device_info.name, device_info.udid);

    verify_profile_includes_device(&prepared.app_dir, &device_info.udid)?;

    log::info!(
        "installing to {} device {}",
        target.connection,
        device_info.udid
    );
    let throttle = Mutex::new(PercentThrottle::new(INSTALL_PERCENT_STEP));
    let on_percent = |raw: u64| {
        let next = throttle.lock().expect("install throttle").accept(raw);
        if let Some(percent) = next {
            progress(&Progress::InstallPercent(percent));
        }
    };
    install_app(provider, &prepared.app_dir, on_percent)
        .await
        .map_err(map_install_error)?;
    let last = throttle.lock().expect("install throttle").finish();
    if let Some(percent) = last {
        progress(&Progress::InstallPercent(percent));
    }

    log::info!("install complete");
    log::info!("{TRUST_HINT}");
    Ok(())
}

fn prepare_signed_app(package: &Path) -> Result<PreparedApp> {
    if package.is_dir() {
        let is_app = package
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"));
        if !is_app {
            bail!(
                "install expects a signed .ipa file or .app directory, got: {}",
                package.display()
            );
        }
        return Ok(PreparedApp {
            app_dir: package.to_path_buf(),
            temp_root: None,
        });
    }
    if !package.is_file() {
        bail!(
            "package is not a file or .app directory: {}",
            package.display()
        );
    }
    extract_ipa_to_temp(package)
}

fn extract_ipa_to_temp(ipa: &Path) -> Result<PreparedApp> {
    let file =
        File::open(ipa).map_err(|err| anyhow!("failed to open IPA {}: {err}", ipa.display()))?;
    let mut archive = ZipArchive::new(file).map_err(|_| anyhow!("{}", errors::INVALID_IPA))?;

    let temp_root = temp_extract_dir();
    fs::create_dir_all(&temp_root).map_err(|err| {
        anyhow!(
            "failed to create temp directory {}: {err}",
            temp_root.display()
        )
    })?;

    let extract_result = (|| -> Result<PathBuf> {
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|_| anyhow!("{}", errors::INVALID_IPA))?;
            let Some(rel) = entry.enclosed_name() else {
                continue;
            };
            let out_path = temp_root.join(rel);
            if entry.is_dir() {
                fs::create_dir_all(&out_path)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out_file = File::create(&out_path)?;
                io::copy(&mut entry, &mut out_file)?;
                #[cfg(unix)]
                if let Some(mode) = entry.unix_mode() {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(&out_path, fs::Permissions::from_mode(mode));
                }
            }
        }
        find_payload_app(&temp_root)
    })();

    match extract_result {
        Ok(app_dir) => Ok(PreparedApp {
            app_dir,
            temp_root: Some(temp_root),
        }),
        Err(err) => {
            let _ = fs::remove_dir_all(&temp_root);
            Err(err)
        }
    }
}

fn find_payload_app(root: &Path) -> Result<PathBuf> {
    let payload = root.join("Payload");
    if !payload.is_dir() {
        bail!("{}", errors::INVALID_IPA);
    }
    let mut apps = Vec::new();
    for entry in fs::read_dir(&payload)? {
        let path = entry?.path();
        if path.is_dir()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        {
            apps.push(path);
        }
    }
    match apps.as_slice() {
        [one] => Ok(one.clone()),
        _ => bail!("{}", errors::INVALID_IPA),
    }
}

/// Reject unsigned bundles before touching USB.
pub fn verify_app_signed(app_dir: &Path) -> Result<()> {
    let code_resources = app_dir.join("_CodeSignature").join("CodeResources");
    let profile = app_dir.join("embedded.mobileprovision");
    if !code_resources.is_file() || !profile.is_file() {
        bail!("{NOT_SIGNED}");
    }
    Ok(())
}

/// Read `ProvisionedDevices` from `<app_dir>/embedded.mobileprovision` when present.
pub(crate) fn read_provisioned_devices(app_dir: &Path) -> Option<Vec<String>> {
    let profile_path = app_dir.join("embedded.mobileprovision");
    let bytes = fs::read(&profile_path).ok()?;
    parse_provisioned_devices(&bytes)
}

/// Check `ProvisionedDevices` in `embedded.mobileprovision` when present.
pub fn verify_profile_includes_device(app_dir: &Path, udid: &str) -> Result<()> {
    let profile_path = app_dir.join("embedded.mobileprovision");
    let bytes = fs::read(&profile_path)
        .map_err(|err| anyhow!("failed to read {}: {err}", profile_path.display()))?;
    let Some(devices) = parse_provisioned_devices(&bytes) else {
        // Enterprise / App Store / wildcard profiles without ProvisionedDevices.
        return Ok(());
    };
    if devices.iter().any(|item| item.eq_ignore_ascii_case(udid)) {
        return Ok(());
    }
    bail!(
        "signed package provisioning profile does not include device {udid}; \
run muxdrome sign <ipa> --udid {udid} first"
    );
}

fn parse_provisioned_devices(profile_bytes: &[u8]) -> Option<Vec<String>> {
    let start = find_subslice(profile_bytes, b"<?xml")?;
    let end_tag = b"</plist>";
    let end_rel = find_subslice(&profile_bytes[start..], end_tag)?;
    let xml = &profile_bytes[start..start + end_rel + end_tag.len()];
    let value = plist::from_bytes::<plist::Value>(xml).ok()?;
    let dict = value.as_dictionary()?;
    let list = dict.get("ProvisionedDevices")?.as_array()?;
    Some(
        list.iter()
            .filter_map(plist::Value::as_string)
            .map(ToString::to_string)
            .collect(),
    )
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn temp_extract_dir() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("muxdrome-install-{}-{nanos}", std::process::id()))
}

fn map_install_error(err: impl std::fmt::Display) -> anyhow::Error {
    errors::map_classified(err, classify_install_error, "install detail")
}

fn classify_install_error(text: &str) -> String {
    if let Some(message) = errors::classify_install_like(text) {
        return message;
    }
    "install failed".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::{INSTALL_REJECTED, INVALID_IPA, NOT_PAIRED_OR_TRUSTED};
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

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
    fn device_select_messages_are_stable() {
        assert!(devices::NO_DEVICE.contains("USB"));
        assert!(devices::NO_DEVICE.contains("Wi-Fi"));
        assert!(devices::MANY_USB.contains("multiple"));
        assert!(devices::MANY_NETWORK.contains("multiple"));
    }

    #[test]
    fn unsigned_app_is_rejected_with_sign_hint() {
        let dir = temp_test_dir("unsigned");
        let err = verify_app_signed(&dir).unwrap_err().to_string();
        assert!(err.contains("muxdrome sign"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn signed_app_passes_local_check() {
        let dir = temp_test_dir("signed");
        fs::create_dir_all(dir.join("_CodeSignature")).unwrap();
        fs::write(dir.join("_CodeSignature/CodeResources"), b"ok").unwrap();
        fs::write(dir.join("embedded.mobileprovision"), b"ok").unwrap();
        verify_app_signed(&dir).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ipa_inspection_reports_size_and_signature_state() {
        let dir = temp_test_dir("inspect-ipa");
        for (name, signed) in [("unsigned", false), ("signed", true)] {
            let path = dir.join(format!("{name}.ipa"));
            let mut archive = ZipWriter::new(File::create(&path).unwrap());
            archive
                .add_directory("Payload/Demo.app", SimpleFileOptions::default())
                .unwrap();
            archive
                .start_file("Payload/Demo.app/Demo", SimpleFileOptions::default())
                .unwrap();
            archive.write_all(b"app").unwrap();
            if signed {
                archive
                    .start_file(
                        "Payload/Demo.app/_CodeSignature/CodeResources",
                        SimpleFileOptions::default(),
                    )
                    .unwrap();
                archive.write_all(b"signature").unwrap();
                archive
                    .start_file(
                        "Payload/Demo.app/embedded.mobileprovision",
                        SimpleFileOptions::default(),
                    )
                    .unwrap();
                archive.write_all(b"profile").unwrap();
            }
            archive.finish().unwrap();

            let info = inspect_ipa(&path).unwrap();
            assert_eq!(info.size_bytes, fs::metadata(&path).unwrap().len());
            assert_eq!(info.signed, signed);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn profile_device_check_matches_or_prompts_resign_with_udid() {
        let dir = temp_test_dir("profile");
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>ProvisionedDevices</key>
<array><string>00008150-000969E03C47401C</string></array>
</dict></plist>"#;
        let mut cms = b"CMS-HEADER".to_vec();
        cms.extend_from_slice(xml.as_bytes());
        cms.extend_from_slice(b"CMS-TRAILER");
        fs::write(dir.join("embedded.mobileprovision"), cms).unwrap();

        verify_profile_includes_device(&dir, "00008150-000969e03c47401c").unwrap();
        let err = verify_profile_includes_device(&dir, "00008120-00066CE114380032")
            .unwrap_err()
            .to_string();
        assert!(err.contains("--udid 00008120-00066CE114380032"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    fn temp_test_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "muxdrome-install-test-{}-{label}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}
