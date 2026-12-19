//! Resign an IPA with the logged-in Apple ID. Does not talk to a device.
//!
//! Writes the signed `.app` and a matching `-signed.ipa` under `$MUXDROME_HOME/work/`.
//! Optional `--bundle-id` / `--name` rewrite a temp IPA copy before signing.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use anyhow::{anyhow, bail, Result};
use isideload::anisette::remote_v3::ANISETTE_STATE_KEY;
use isideload::dev::certificates::DevelopmentCertificate;
use isideload::dev::developer_session::DeveloperSession;
use isideload::dev::devices::DevicesApi;
use isideload::dev::teams::TeamsApi;
use isideload::sideload::builder::{
    ExtensionsBehavior, ExtensionsBehaviorSelection, MaxCertsBehavior,
};
use isideload::sideload::{SideloaderBuilder, TeamSelection};
use isideload::util::callbacks::ExtensionsBehaviorCallbackBox;
use rootcause::prelude::*;

use crate::config;
use crate::credentials;
use crate::devices;
use crate::errors::{self, CERT_LIMIT_REFUSED};
use crate::interact::Interact;
use crate::login;
use crate::overrides::{self, AppOverrides};
use crate::progress::{ProgressCallback, SignStage, SignStages};
use crate::style::green;
use crate::vault::VaultStorage;

pub(crate) const MACHINE_NAME: &str = "muxdrome";

pub async fn run(
    ipa: PathBuf,
    overrides: AppOverrides,
    udid: Option<String>,
    io: Arc<dyn Interact>,
    progress: ProgressCallback,
) -> Result<()> {
    run_with_output(ipa, overrides, udid, io, progress).await?;
    Ok(())
}

pub async fn run_with_output(
    ipa: PathBuf,
    mut overrides: AppOverrides,
    udid: Option<String>,
    io: Arc<dyn Interact>,
    progress: ProgressCallback,
) -> Result<PathBuf> {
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
    log::info!("config path {}", green(path.display()));

    let email = login::choose_existing_account(&path, &cfg, io.as_ref())?;
    log::info!("using apple_id {}", green(&email));

    // One keychain vault read (plus one-time legacy migration) for password,
    // Anisette state, and the development-cert private key.
    let password_key = credentials::password_key(&email);
    let cert_key = credentials::cert_key(&email);
    VaultStorage::muxdrome().warmup(&[
        password_key.as_str(),
        ANISETTE_STATE_KEY,
        cert_key.as_str(),
    ])?;

    let Some(password) = password_or_connect(&path, &email, io.clone()).await? else {
        return Err(errors::warned(errors::NOT_LOGGED_IN));
    };

    // Connect may have written anisette_url; reload before talking to Apple.
    let (_, cfg) = config::load()?;
    let Some(anisette_url) = cfg.anisette_url.filter(|value| !value.is_empty()) else {
        bail!("anisette_url is not set; run muxdrome connect first");
    };
    let anisette_provider = cfg.anisette.unwrap_or(config::Anisette::RemoteV3);
    log::info!("anisette_provider {}", green(anisette_provider));
    log::info!("using anisette_url {}", green(&anisette_url));

    let stages = Arc::new(SignStages::new(progress));
    stages.report(SignStage::Connecting);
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
        .map_err(map_sign_error)?;

    let team = if let Some(udid) = udid.as_deref() {
        let teams = session.list_teams().await.map_err(map_sign_error)?;
        let team = teams
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("no developer teams available for {email}"))?;
        let team_name = team.name.as_deref().unwrap_or("unnamed");
        log::info!("team {} id {}", green(team_name), green(&team.team_id));
        stages.report(SignStage::RegisteringDevice);
        log::info!("registering device {} on the developer team", green(udid));
        session
            .ensure_device_registered(&team, "muxdrome-device", udid, None)
            .await
            .map_err(map_sign_error)?;
        Some(team)
    } else {
        None
    };

    let work = config::work_dir()?;
    std::fs::create_dir_all(&work)
        .map_err(|err| anyhow!("failed to create work directory {}: {err}", work.display()))?;
    log::info!("work directory {}", green(work.display()));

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
            .build();

    log::info!("signing {}", green(ipa.display()));
    let input_ipa = ipa.clone();
    let prepared = overrides::prepare_ipa(&ipa, &overrides)?;
    let sign_stages = stages.clone();
    let on_sign_progress = move |value: f32| {
        sign_stages.report(SignStage::from_isideload(value));
        std::future::ready(())
    };
    let (signed_temp, _special) = sideloader
        .sign_app(
            prepared.path.clone(),
            team,
            false,
            Some(on_sign_progress),
            None,
            None,
        )
        .await
        .map_err(map_sign_error)?;

    let dest = place_signed_app(&signed_temp, &work)?;
    log::info!("signed app {}", green(dest.display()));
    log::info!(
        "verify with: {}",
        green(format!("codesign -dv {}", dest.display()))
    );

    stages.report(SignStage::Packaging);
    let ipa_dest = work.join(signed_ipa_file_name(&input_ipa)?);
    pack_signed_ipa(&dest, &ipa_dest)?;
    log::info!("signed ipa {}", green(ipa_dest.display()));
    stages.report(SignStage::Signed);
    log_codesign_summary(&email, &dest, &ipa_dest);
    Ok(ipa_dest)
}

/// Run `codesign -dvv` and log a short subset of fields (macOS).
fn log_codesign_summary(apple_id: &str, app: &Path, ipa: &Path) {
    let mut summary = match codesign_display(app) {
        Ok(text) => CodesignSummary::parse(&text),
        Err(err) => {
            log::warn!("codesign verify failed for {}: {err}", app.display());
            CodesignSummary::default()
        }
    };
    let (bundle_id, name) = read_app_identity(app);
    summary.apple_id = Some(apple_id.to_string());
    summary.bundle_id = bundle_id;
    summary.name = name;
    summary.devices = crate::install::read_provisioned_devices(app)
        .filter(|list| !list.is_empty())
        .map(|list| list.join(", "));
    summary.app_path = Some(app.display().to_string());
    summary.ipa_path = Some(ipa.display().to_string());
    if summary.codesign_empty() {
        log::warn!("codesign returned no summary fields for {}", app.display());
    }
    summary.log_info();
}

/// Read signed `CFBundleIdentifier` and display name from `<app>/Info.plist`.
fn read_app_identity(app: &Path) -> (Option<String>, Option<String>) {
    let plist_path = app.join("Info.plist");
    let dict = match plist::Value::from_file(&plist_path) {
        Ok(plist::Value::Dictionary(dict)) => dict,
        Ok(_) => return (None, None),
        Err(err) => {
            log::debug!("failed to read {}: {err}", plist_path.display());
            return (None, None);
        }
    };
    let get = |key: &str| {
        dict.get(key)
            .and_then(plist::Value::as_string)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string)
    };
    let bundle_id = get("CFBundleIdentifier");
    let name = get("CFBundleDisplayName").or_else(|| get("CFBundleName"));
    (bundle_id, name)
}

fn codesign_display(app: &Path) -> Result<String> {
    let output = Command::new("codesign")
        .args(["-dvv"])
        .arg(app)
        .output()
        .map_err(|err| anyhow!("failed to run codesign: {err}"))?;
    // codesign writes details to stderr even on success.
    let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
    if text.trim().is_empty() {
        text = String::from_utf8_lossy(&output.stdout).into_owned();
    }
    if !output.status.success() {
        let detail = text.trim();
        if detail.is_empty() {
            bail!("codesign exited {}", output.status);
        }
        bail!("{detail}");
    }
    Ok(text)
}

#[derive(Debug, Default, PartialEq, Eq)]
struct CodesignSummary {
    apple_id: Option<String>,
    bundle_id: Option<String>,
    name: Option<String>,
    identifier: Option<String>,
    team: Option<String>,
    authority: Option<String>,
    signed_time: Option<String>,
    format: Option<String>,
    signature_size: Option<String>,
    devices: Option<String>,
    app_path: Option<String>,
    ipa_path: Option<String>,
}

impl CodesignSummary {
    fn parse(text: &str) -> Self {
        let mut summary = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            match key.trim() {
                "Identifier" => summary.identifier = Some(value.to_string()),
                "TeamIdentifier" => summary.team = Some(value.to_string()),
                // First Authority= is the leaf development certificate.
                "Authority" if summary.authority.is_none() => {
                    summary.authority = Some(value.to_string());
                }
                "Signed Time" => summary.signed_time = Some(value.to_string()),
                "Format" => summary.format = Some(value.to_string()),
                "Signature size" => summary.signature_size = Some(value.to_string()),
                _ => {}
            }
        }
        summary
    }

    fn codesign_empty(&self) -> bool {
        self.identifier.is_none()
            && self.team.is_none()
            && self.authority.is_none()
            && self.signed_time.is_none()
            && self.format.is_none()
            && self.signature_size.is_none()
    }

    fn rows(&self) -> Vec<(&'static str, &str)> {
        let mut rows = Vec::new();
        if let Some(value) = &self.apple_id {
            rows.push(("apple_id", value.as_str()));
        }
        if let Some(value) = &self.bundle_id {
            rows.push(("bundle_id", value.as_str()));
        }
        if let Some(value) = &self.name {
            rows.push(("name", value.as_str()));
        }
        if let Some(value) = &self.identifier {
            rows.push(("identifier", value.as_str()));
        }
        if let Some(value) = &self.team {
            rows.push(("team", value.as_str()));
        }
        if let Some(value) = &self.authority {
            // Leaf development certificate used to sign the app.
            rows.push(("authority", value.as_str()));
        }
        if let Some(value) = &self.signed_time {
            rows.push(("signed", value.as_str()));
        }
        if let Some(value) = &self.format {
            rows.push(("format", value.as_str()));
        }
        if let Some(value) = &self.signature_size {
            rows.push(("signature_size", value.as_str()));
        }
        if let Some(value) = &self.devices {
            rows.push(("devices", value.as_str()));
        }
        if let Some(value) = &self.app_path {
            rows.push(("app", value.as_str()));
        }
        if let Some(value) = &self.ipa_path {
            rows.push(("ipa", value.as_str()));
        }
        rows
    }

    fn log_info(&self) {
        let table = render_ansi_table(&[("field", "value")], &self.rows());
        log::info!("codesign summary:\n{table}");
    }
}

/// Simple two-column ANSI box table (no extra crate).
fn render_ansi_table(header: &[(&str, &str)], rows: &[(&str, &str)]) -> String {
    const RESET: &str = "\x1b[0m";
    const BOLD: &str = "\x1b[1m";
    const DIM: &str = "\x1b[2m";
    const CYAN: &str = "\x1b[36m";

    let mut width_key = header.first().map(|(k, _)| display_width(k)).unwrap_or(0);
    let mut width_val = header.first().map(|(_, v)| display_width(v)).unwrap_or(0);
    for (key, value) in rows {
        width_key = width_key.max(display_width(key));
        width_val = width_val.max(display_width(value));
    }

    let mut out = String::new();
    out.push_str(&format!(
        "{DIM}┌─{}─┬─{}─┐{RESET}\n",
        "─".repeat(width_key),
        "─".repeat(width_val)
    ));
    if let Some((key, value)) = header.first() {
        out.push_str(&format!(
            "{DIM}│{RESET} {BOLD}{CYAN}{key:<width_key$}{RESET} {DIM}│{RESET} {BOLD}{CYAN}{value:<width_val$}{RESET} {DIM}│{RESET}\n",
            width_key = width_key,
            width_val = width_val
        ));
    }
    out.push_str(&format!(
        "{DIM}├─{}─┼─{}─┤{RESET}\n",
        "─".repeat(width_key),
        "─".repeat(width_val)
    ));
    for (key, value) in rows {
        let key_style = if *key == "authority" { BOLD } else { "" };
        out.push_str(&format!(
            "{DIM}│{RESET} {key_style}{key:<width_key$}{RESET} {DIM}│{RESET} {key_style}{value:<width_val$}{RESET} {DIM}│{RESET}\n",
            width_key = width_key,
            width_val = width_val
        ));
    }
    out.push_str(&format!(
        "{DIM}└─{}─┴─{}─┘{RESET}",
        "─".repeat(width_key),
        "─".repeat(width_val)
    ));
    out
}

fn display_width(text: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(text)
}

/// Terminal / GUI max-certs prompt body. Front-ends call this from [`Interact::max_certs`].
pub fn max_certs_prompt(
    io: &dyn Interact,
    certs: Vec<DevelopmentCertificate>,
) -> Result<Option<Vec<String>>, Report> {
    log::error!("development certificate limit reached");
    for (index, cert) in certs.iter().enumerate() {
        let name = cert.name.as_deref().unwrap_or("unnamed");
        let machine = cert.machine_name.as_deref().unwrap_or("unknown machine");
        log::info!("  {}  {name} ({machine})", index + 1);
    }
    log::info!("revoking a certificate makes apps already signed with it stop working");

    let answer = io
        .ask("Revoke a certificate? [y/N] ")
        .map_err(|_| report!("failed to read input"))?;
    if !wants_revoke(&answer) {
        log::error!("{CERT_LIMIT_REFUSED}");
        return Ok(None);
    }

    let selection = io
        .ask("Certificate numbers to revoke (comma-separated), or Enter to cancel: ")
        .map_err(|_| report!("failed to read input"))?;
    match serials_for_selection(&selection, &certs) {
        Some(serials) if !serials.is_empty() => {
            log::info!("revoking {} certificate(s)", serials.len());
            Ok(Some(serials))
        }
        _ => {
            log::error!("{CERT_LIMIT_REFUSED}");
            Ok(None)
        }
    }
}

pub fn wants_revoke(answer: &str) -> bool {
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// Empty / y / yes continues into connect; anything else skips.
pub fn wants_connect_now(answer: &str) -> bool {
    matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "" | "y" | "yes"
    )
}

async fn password_or_connect(
    path: &Path,
    email: &str,
    io: Arc<dyn Interact>,
) -> Result<Option<String>> {
    if let Some(password) = credentials::load_password(email)? {
        log::info!("using keychain password for {}", green(email));
        return Ok(Some(password));
    }

    log::warn!("⚠ Apple ID account not connected: {email}");
    io.say(&format!("{email} is not connected."));
    io.say("Connect this Apple ID now to continue signing.");
    let answer = io.ask("Connect now? [Y/n] ")?;
    if !wants_connect_now(&answer) {
        log::warn!("⚠ {}", errors::NOT_LOGGED_IN);
        return Ok(None);
    }

    let (_, cfg) = config::load()?;
    login::connect_account(path, &cfg, email, io).await?;
    match credentials::load_password(email)? {
        Some(password) => {
            log::info!("using keychain password for {}", green(email));
            Ok(Some(password))
        }
        None => bail!("Apple ID account connect finished but keychain password is missing"),
    }
}

/// Parse `1,3`-style indexes into certificate serial numbers. Empty / invalid → None.
pub fn serials_for_selection(input: &str, certs: &[DevelopmentCertificate]) -> Option<Vec<String>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut serials = Vec::new();
    for part in trimmed.split(',') {
        let index: usize = part.trim().parse().ok()?;
        if index == 0 || index > certs.len() {
            return None;
        }
        let serial = certs[index - 1].serial_number.as_ref()?;
        if serial.is_empty() {
            return None;
        }
        if !serials.iter().any(|item| item == serial) {
            serials.push(serial.clone());
        }
    }
    if serials.is_empty() {
        None
    } else {
        Some(serials)
    }
}

pub fn place_signed_app(signed_temp: &Path, work: &Path) -> Result<PathBuf> {
    let name = signed_temp.file_name().ok_or_else(|| {
        anyhow!(
            "signed app path has no file name: {}",
            signed_temp.display()
        )
    })?;
    let dest = work.join(name);
    if dest.exists() {
        if dest.is_dir() {
            std::fs::remove_dir_all(&dest)
                .map_err(|err| anyhow!("failed to replace {}: {err}", dest.display()))?;
        } else {
            std::fs::remove_file(&dest)
                .map_err(|err| anyhow!("failed to replace {}: {err}", dest.display()))?;
        }
    }
    copy_dir_recursive(signed_temp, &dest)?;
    Ok(dest)
}

/// `app-unsigned.ipa` → `app-signed.ipa`; otherwise append `-signed`.
pub fn signed_ipa_file_name(input_ipa: &Path) -> Result<String> {
    let stem = input_ipa
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("IPA path has no file stem: {}", input_ipa.display()))?;
    let base = stem.strip_suffix("-unsigned").unwrap_or(stem);
    if base.is_empty() {
        bail!("IPA path has no file stem: {}", input_ipa.display());
    }
    Ok(format!("{base}-signed.ipa"))
}

/// Zip a signed `.app` as `Payload/<name>.app` into `dest_ipa`.
pub fn pack_signed_ipa(app_bundle: &Path, dest_ipa: &Path) -> Result<()> {
    if !app_bundle.is_dir() {
        bail!("signed app is not a directory: {}", app_bundle.display());
    }
    let app_name = app_bundle
        .file_name()
        .ok_or_else(|| anyhow!("signed app path has no file name: {}", app_bundle.display()))?;
    let app_name = app_name.to_string_lossy();
    if !app_name.ends_with(".app") {
        bail!("signed app is not a .app bundle: {}", app_bundle.display());
    }

    let tmp = dest_ipa.with_extension("ipa.part");
    let pack_result = write_ipa_archive(app_bundle, &app_name, &tmp);
    if let Err(err) = pack_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if dest_ipa.exists() {
        std::fs::remove_file(dest_ipa)
            .map_err(|err| anyhow!("failed to replace {}: {err}", dest_ipa.display()))?;
    }
    std::fs::rename(&tmp, dest_ipa).map_err(|err| {
        let _ = std::fs::remove_file(&tmp);
        anyhow!(
            "failed to move {} → {}: {err}",
            tmp.display(),
            dest_ipa.display()
        )
    })?;
    Ok(())
}

fn write_ipa_archive(app_bundle: &Path, app_name: &str, dest: &Path) -> Result<()> {
    let file =
        File::create(dest).map_err(|err| anyhow!("failed to create {}: {err}", dest.display()))?;
    let mut zip = ZipWriter::new(file);
    let dir_opts = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .unix_permissions(0o755);
    zip.add_directory("Payload", dir_opts)
        .map_err(|err| anyhow!("failed to write IPA Payload: {err}"))?;
    add_bundle_to_zip(&mut zip, app_bundle, &format!("Payload/{app_name}"))?;
    zip.finish()
        .map_err(|err| anyhow!("failed to finish IPA {}: {err}", dest.display()))?;
    Ok(())
}

fn add_bundle_to_zip(zip: &mut ZipWriter<File>, src: &Path, zip_prefix: &str) -> Result<()> {
    let dir_opts = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .unix_permissions(unix_mode(src, 0o755));
    zip.add_directory(zip_prefix, dir_opts)
        .map_err(|err| anyhow!("failed to write IPA directory {zip_prefix}: {err}"))?;

    let mut entries: Vec<_> = std::fs::read_dir(src)
        .map_err(|err| anyhow!("failed to read {}: {err}", src.display()))?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|err| anyhow!("failed to read {}: {err}", src.display()))?;
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        let from = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let zip_name = format!("{zip_prefix}/{name}");
        let file_type = entry
            .file_type()
            .map_err(|err| anyhow!("failed to stat {}: {err}", from.display()))?;
        if file_type.is_dir() {
            add_bundle_to_zip(zip, &from, &zip_name)?;
        } else if file_type.is_symlink() {
            log::warn!("skipping symlink {}", from.display());
        } else {
            let opts = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .unix_permissions(unix_mode(&from, 0o644));
            zip.start_file(&zip_name, opts)
                .map_err(|err| anyhow!("failed to write IPA entry {zip_name}: {err}"))?;
            let mut input = File::open(&from)
                .map_err(|err| anyhow!("failed to open {}: {err}", from.display()))?;
            std::io::copy(&mut input, zip)
                .map_err(|err| anyhow!("failed to copy {} into IPA: {err}", from.display()))?;
        }
    }
    Ok(())
}

fn unix_mode(path: &Path, fallback: u32) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|meta| meta.permissions().mode() & 0o7777)
            .unwrap_or(fallback)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        fallback
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)
        .map_err(|err| anyhow!("failed to create {}: {err}", dst.display()))?;
    for entry in
        std::fs::read_dir(src).map_err(|err| anyhow!("failed to read {}: {err}", src.display()))?
    {
        let entry = entry.map_err(|err| anyhow!("failed to read {}: {err}", src.display()))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let file_type = entry
            .file_type()
            .map_err(|err| anyhow!("failed to stat {}: {err}", from.display()))?;
        if file_type.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if file_type.is_symlink() {
            // Signed bundles should not need symlinks; skip rather than copying secrets oddly.
            log::warn!("skipping symlink {}", from.display());
        } else {
            std::fs::copy(&from, &to).map_err(|err| {
                anyhow!(
                    "failed to copy {} → {}: {err}",
                    from.display(),
                    to.display()
                )
            })?;
        }
    }
    Ok(())
}

pub fn map_sign_error(err: impl std::fmt::Display) -> anyhow::Error {
    errors::map_classified(err, classify_sign_error, "sign detail")
}

pub fn classify_sign_error(text: &str) -> String {
    errors::classify_sign_like(text).unwrap_or_else(|| "signing failed".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_or_no_refuses_revoke() {
        assert!(!wants_revoke(""));
        assert!(!wants_revoke("n"));
        assert!(!wants_revoke("N"));
        assert!(!wants_revoke("no"));
        assert!(!wants_revoke(" anything "));
    }

    #[test]
    fn yes_accepts_revoke() {
        assert!(wants_revoke("y"));
        assert!(wants_revoke("Y"));
        assert!(wants_revoke("yes"));
        assert!(wants_revoke("YES"));
    }

    #[test]
    fn empty_or_yes_starts_connect() {
        assert!(wants_connect_now(""));
        assert!(wants_connect_now("y"));
        assert!(wants_connect_now("YES"));
        assert!(!wants_connect_now("n"));
        assert!(!wants_connect_now("no"));
    }

    #[test]
    fn refuse_path_returns_no_serials() {
        // Empty answer after "revoke?" maps to Ok(None) in the prompt — no revoke call.
        let certs = sample_certs();
        assert_eq!(serials_for_selection("", &certs), None);
        assert_eq!(serials_for_selection("  ", &certs), None);
    }

    #[test]
    fn selection_maps_indexes_to_serials() {
        let certs = sample_certs();
        assert_eq!(
            serials_for_selection("1", &certs),
            Some(vec!["SERIAL-A".to_string()])
        );
        assert_eq!(
            serials_for_selection("2,1", &certs),
            Some(vec!["SERIAL-B".to_string(), "SERIAL-A".to_string()])
        );
        assert_eq!(serials_for_selection("0", &certs), None);
        assert_eq!(serials_for_selection("9", &certs), None);
        assert_eq!(serials_for_selection("x", &certs), None);
    }

    #[test]
    fn cert_limit_message_mentions_invalidate() {
        let message =
            classify_sign_error("Developer error 7460: Maximum number of certificates reached");
        assert_eq!(message, CERT_LIMIT_REFUSED);
        assert!(message.contains("not revoked"), "{message}");
        assert!(message.contains("invalidate"), "{message}");
    }

    #[test]
    fn invalid_archive_is_labeled() {
        let message =
            classify_sign_error("Failed to open application archive: invalid Zip archive");
        assert_eq!(message, errors::INVALID_IPA);
    }

    #[test]
    fn app_id_quota_is_labeled() {
        let message = classify_sign_error(
            "Your maximum App ID limit has been reached. You may create up to 10 App IDs every 7 days.",
        );
        assert_eq!(message, errors::APP_ID_QUOTA);
    }

    #[test]
    fn codesign_summary_keeps_leaf_authority() {
        let text = "\
Identifier=com.example.app.TEAM
Format=app bundle with Mach-O thin (arm64)
Signature size=4845
Authority=iPhone Developer: dev@example.com (ABCD)
Authority=Apple Worldwide Developer Relations Certification Authority
Authority=Apple Root CA
Signed Time=Dec 17, 2026 at 10:55:53
TeamIdentifier=Y2N8B86PXV
";
        let summary = CodesignSummary::parse(text);
        assert_eq!(summary.identifier.as_deref(), Some("com.example.app.TEAM"));
        assert_eq!(summary.team.as_deref(), Some("Y2N8B86PXV"));
        assert_eq!(
            summary.authority.as_deref(),
            Some("iPhone Developer: dev@example.com (ABCD)")
        );
        assert_eq!(
            summary.signed_time.as_deref(),
            Some("Dec 17, 2026 at 10:55:53")
        );
        assert_eq!(
            summary.format.as_deref(),
            Some("app bundle with Mach-O thin (arm64)")
        );
        assert_eq!(summary.signature_size.as_deref(), Some("4845"));
    }

    #[test]
    fn codesign_summary_renders_ansi_table() {
        let summary = CodesignSummary {
            apple_id: Some("dev@example.com".into()),
            bundle_id: Some("com.example.app.TEAM".into()),
            name: Some("Muxdrome Test".into()),
            identifier: Some("com.example.app.TEAM".into()),
            team: Some("Y2N8B86PXV".into()),
            authority: Some("iPhone Developer: dev@example.com (ABCD)".into()),
            signed_time: Some("Dec 17, 2026 at 10:55:53".into()),
            format: Some("app bundle with Mach-O thin (arm64)".into()),
            signature_size: Some("4845".into()),
            devices: Some("00008150-000969E03C47401C".into()),
            app_path: Some("/Users/keesh/.config/muxdrome/work/arkomobile.app".into()),
            ipa_path: Some("/Users/keesh/.config/muxdrome/work/arkomobile-signed.ipa".into()),
        };
        let table = render_ansi_table(&[("field", "value")], &summary.rows());
        assert!(table.contains("apple_id"), "{table}");
        assert!(table.contains("dev@example.com"), "{table}");
        assert!(table.contains("bundle_id"), "{table}");
        assert!(table.contains("com.example.app.TEAM"), "{table}");
        assert!(table.contains("name"), "{table}");
        assert!(table.contains("Muxdrome Test"), "{table}");
        assert!(table.contains("authority"), "{table}");
        assert!(
            table.contains("iPhone Developer: dev@example.com (ABCD)"),
            "{table}"
        );
        assert!(table.contains("devices"), "{table}");
        assert!(table.contains("00008150-000969E03C47401C"), "{table}");
        assert!(
            table.contains("/Users/keesh/.config/muxdrome/work/arkomobile.app"),
            "{table}"
        );
        assert!(
            table.contains("/Users/keesh/.config/muxdrome/work/arkomobile-signed.ipa"),
            "{table}"
        );
        assert!(table.contains('┌'), "{table}");
        assert!(table.contains('\x1b'), "{table}");
    }

    #[test]
    fn read_app_identity_reads_bundle_id_and_display_name() {
        let dir = std::env::temp_dir().join(format!("muxdrome-sign-id-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut dict = plist::Dictionary::new();
        dict.insert(
            "CFBundleIdentifier".into(),
            plist::Value::String("com.example.app.TEAM".into()),
        );
        dict.insert(
            "CFBundleDisplayName".into(),
            plist::Value::String("Muxdrome Test".into()),
        );
        plist::Value::Dictionary(dict)
            .to_file_binary(dir.join("Info.plist"))
            .unwrap();

        let (bundle_id, name) = read_app_identity(&dir);
        assert_eq!(bundle_id.as_deref(), Some("com.example.app.TEAM"));
        assert_eq!(name.as_deref(), Some("Muxdrome Test"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn signed_ipa_name_replaces_unsigned_suffix() {
        assert_eq!(
            signed_ipa_file_name(Path::new("arkomobile-unsigned.ipa")).unwrap(),
            "arkomobile-signed.ipa"
        );
        assert_eq!(
            signed_ipa_file_name(Path::new("/tmp/app-unsigned.ipa")).unwrap(),
            "app-signed.ipa"
        );
        assert_eq!(
            signed_ipa_file_name(Path::new("Demo.ipa")).unwrap(),
            "Demo-signed.ipa"
        );
    }

    #[test]
    fn pack_signed_ipa_writes_payload_bundle() {
        let root =
            std::env::temp_dir().join(format!("muxdrome-pack-ipa-{}-{}", std::process::id(), "ok"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let app = root.join("Demo.app");
        std::fs::create_dir_all(app.join("Frameworks")).unwrap();
        std::fs::write(app.join("Info.plist"), b"plist").unwrap();
        let binary = app.join("Demo");
        std::fs::write(&binary, b"macho").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(app.join("Frameworks").join("Lib"), b"lib").unwrap();

        let ipa = root.join("Demo-signed.ipa");
        pack_signed_ipa(&app, &ipa).unwrap();

        let file = File::open(&ipa).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let names: Vec<String> = (0..archive.len())
            .map(|index| archive.by_index(index).unwrap().name().unwrap().to_string())
            .collect();
        assert!(names.iter().any(|name| name == "Payload/"), "{names:?}");
        assert!(
            names.iter().any(|name| name == "Payload/Demo.app/"),
            "{names:?}"
        );
        assert!(
            names.iter().any(|name| name == "Payload/Demo.app/Demo"),
            "{names:?}"
        );
        assert!(
            names
                .iter()
                .any(|name| name == "Payload/Demo.app/Frameworks/Lib"),
            "{names:?}"
        );
        {
            let mut packed = archive.by_name("Payload/Demo.app/Demo").unwrap();
            let mut body = Vec::new();
            std::io::Read::read_to_end(&mut packed, &mut body).unwrap();
            assert_eq!(body, b"macho");
            #[cfg(unix)]
            assert_eq!(packed.unix_mode().map(|mode| mode & 0o777), Some(0o755));
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    fn sample_certs() -> Vec<DevelopmentCertificate> {
        vec![
            DevelopmentCertificate {
                name: Some("Cert A".into()),
                certificate_id: None,
                serial_number: Some("SERIAL-A".into()),
                machine_id: None,
                machine_name: Some("muxdrome".into()),
                cert_content: None,
                certificate_platform: None,
                certificate_type: None,
                status: None,
                status_code: None,
                expiration_date: None,
            },
            DevelopmentCertificate {
                name: Some("Cert B".into()),
                certificate_id: None,
                serial_number: Some("SERIAL-B".into()),
                machine_id: None,
                machine_name: Some("other".into()),
                cert_content: None,
                certificate_platform: None,
                certificate_type: None,
                status: None,
                status_code: None,
                expiration_date: None,
            },
        ]
    }
}
