//! Resign an IPA with the logged-in Apple ID. Does not talk to a device.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, bail, Result};
use isideload::dev::certificates::DevelopmentCertificate;
use isideload::dev::developer_session::DeveloperSession;
use isideload::sideload::builder::{
    ExtensionsBehavior, ExtensionsBehaviorSelection, MaxCertsBehavior,
};
use isideload::sideload::{SideloaderBuilder, TeamSelection};
use isideload::anisette::remote_v3::ANISETTE_STATE_KEY;
use isideload::util::callbacks::ExtensionsBehaviorCallbackBox;
use rootcause::prelude::*;

use crate::config;
use crate::credentials;
use crate::login;
use crate::vault::VaultStorage;

pub(crate) const NOT_LOGGED_IN: &str = "not logged in; run muxdrome login first";
pub(crate) const CERT_LIMIT_REFUSED: &str = "certificate limit reached; existing certificates were not revoked \
(revoking would invalidate apps already signed with them)";
pub(crate) const MACHINE_NAME: &str = "muxdrome";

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

    // One keychain vault read (plus one-time legacy migration) for password,
    // Anisette state, and the development-cert private key.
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

    let session = DeveloperSession::from_account(&mut account)
        .await
        .map_err(map_sign_error)?;

    let work = config::work_dir()?;
    std::fs::create_dir_all(&work).map_err(|err| {
        anyhow!("failed to create work directory {}: {err}", work.display())
    })?;
    log::info!("work directory {}", work.display());

    let mut sideloader = SideloaderBuilder::<_, ExtensionsBehaviorCallbackBox>::new(
        session,
        email.clone(),
    )
    .team_selection(TeamSelection::First)
    .max_certs_behavior(MaxCertsBehavior::Prompt(max_certs_prompt))
    .extensions_behavior(ExtensionsBehaviorSelection::Fixed(
        ExtensionsBehavior::RegisterAll,
    ))
    .storage(Box::new(VaultStorage::muxdrome()))
    .machine_name(MACHINE_NAME.to_string())
    .build();

    log::info!("signing {}", ipa.display());
    let (signed_temp, _special) = sideloader
        .sign_app(
            ipa,
            None,
            false,
            None::<fn(f32) -> std::future::Ready<()>>,
            None,
            None,
        )
        .await
        .map_err(map_sign_error)?;

    let dest = place_signed_app(&signed_temp, &work)?;
    log::info!("signed app {}", dest.display());
    log::info!("verify with: codesign -dv {}", dest.display());
    log_codesign_summary(&dest);
    Ok(())
}

/// Run `codesign -dvv` and log a short subset of fields (macOS).
fn log_codesign_summary(app: &Path) {
    match codesign_display(app) {
        Ok(text) => {
            let summary = CodesignSummary::parse(&text);
            if summary.is_empty() {
                log::warn!("codesign returned no summary fields for {}", app.display());
                return;
            }
            summary.log_info();
        }
        Err(err) => {
            log::warn!("codesign verify failed for {}: {err}", app.display());
        }
    }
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
    identifier: Option<String>,
    team: Option<String>,
    authority: Option<String>,
    signed_time: Option<String>,
    format: Option<String>,
    signature_size: Option<String>,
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

    fn is_empty(&self) -> bool {
        self.identifier.is_none()
            && self.team.is_none()
            && self.authority.is_none()
            && self.signed_time.is_none()
            && self.format.is_none()
            && self.signature_size.is_none()
    }

    fn rows(&self) -> Vec<(&'static str, &str)> {
        let mut rows = Vec::new();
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

pub(crate) async fn max_certs_prompt(
    certs: Vec<DevelopmentCertificate>,
) -> Result<Option<Vec<String>>, Report> {
    log::error!("development certificate limit reached");
    for (index, cert) in certs.iter().enumerate() {
        let name = cert.name.as_deref().unwrap_or("unnamed");
        let machine = cert.machine_name.as_deref().unwrap_or("unknown machine");
        log::info!("  {}  {name} ({machine})", index + 1);
    }
    log::info!("revoking a certificate makes apps already signed with it stop working");

    eprint!("Revoke a certificate? [y/N] ");
    let _ = io::stderr().flush();
    let answer = read_line()?;
    if !wants_revoke(&answer) {
        log::error!("{CERT_LIMIT_REFUSED}");
        return Ok(None);
    }

    eprint!("Certificate numbers to revoke (comma-separated), or Enter to cancel: ");
    let _ = io::stderr().flush();
    let selection = read_line()?;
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

fn wants_revoke(answer: &str) -> bool {
    matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    )
}

/// Parse `1,3`-style indexes into certificate serial numbers. Empty / invalid → None.
fn serials_for_selection(
    input: &str,
    certs: &[DevelopmentCertificate],
) -> Option<Vec<String>> {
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

pub(crate) fn place_signed_app(signed_temp: &Path, work: &Path) -> Result<PathBuf> {
    let name = signed_temp
        .file_name()
        .ok_or_else(|| anyhow!("signed app path has no file name: {}", signed_temp.display()))?;
    let dest = work.join(name);
    if dest.exists() {
        if dest.is_dir() {
            std::fs::remove_dir_all(&dest).map_err(|err| {
                anyhow!("failed to replace {}: {err}", dest.display())
            })?;
        } else {
            std::fs::remove_file(&dest).map_err(|err| {
                anyhow!("failed to replace {}: {err}", dest.display())
            })?;
        }
    }
    copy_dir_recursive(signed_temp, &dest)?;
    Ok(dest)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)
        .map_err(|err| anyhow!("failed to create {}: {err}", dst.display()))?;
    for entry in std::fs::read_dir(src)
        .map_err(|err| anyhow!("failed to read {}: {err}", src.display()))?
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

fn read_line() -> Result<String, Report> {
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|_| report!("failed to read input"))?;
    Ok(line.trim().to_string())
}

pub(crate) fn map_sign_error(err: impl std::fmt::Display) -> anyhow::Error {
    let detail = err.to_string();
    let message = classify_sign_error(&detail);
    log::error!("{message}");
    log::debug!("sign detail: {detail}");
    anyhow!(message)
}

pub(crate) fn classify_sign_error(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if lower.contains("7460") || lower.contains("maximum number of certificates") {
        return CERT_LIMIT_REFUSED.to_string();
    }
    if lower.contains("invalid bundle")
        || lower.contains("failed to open application archive")
        || lower.contains("no payload")
        || lower.contains("zip")
    {
        return "invalid IPA: package is not a readable iOS app archive".to_string();
    }
    if login::looks_like_password_rejection(text) {
        return format!("Apple ID password or account rejected; run muxdrome login again");
    }
    if lower.contains("anisette") {
        return "Anisette is unavailable; check anisette_url and try again".to_string();
    }
    if lower.contains("2fa") || lower.contains("verification") {
        return "verification code failed; run muxdrome sign again".to_string();
    }
    "signing failed".to_string()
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
        let message = classify_sign_error("Developer error 7460: Maximum number of certificates reached");
        assert!(message.contains("not revoked"), "{message}");
        assert!(message.contains("invalidate"), "{message}");
    }

    #[test]
    fn invalid_archive_is_labeled() {
        let message = classify_sign_error("Failed to open application archive: invalid Zip archive");
        assert!(message.contains("invalid IPA"), "{message}");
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
        assert_eq!(
            summary.identifier.as_deref(),
            Some("com.example.app.TEAM")
        );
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
            identifier: Some("com.example.app.TEAM".into()),
            team: Some("Y2N8B86PXV".into()),
            authority: Some("iPhone Developer: dev@example.com (ABCD)".into()),
            signed_time: Some("Dec 17, 2026 at 10:55:53".into()),
            format: Some("app bundle with Mach-O thin (arm64)".into()),
            signature_size: Some("4845".into()),
        };
        let table = render_ansi_table(&[("field", "value")], &summary.rows());
        assert!(table.contains("authority"), "{table}");
        assert!(table.contains("iPhone Developer: dev@example.com (ABCD)"), "{table}");
        assert!(table.contains('┌'), "{table}");
        assert!(table.contains('\x1b'), "{table}");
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
