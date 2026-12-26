//! List (and optionally revoke selected) development certificates for the logged-in Apple ID.
//!
//! Does not talk to a device. Revocation always requires selecting certificate
//! numbers and explicit confirmation (defaults to no).

use std::sync::Arc;

use anyhow::{anyhow, bail, Result};
use isideload::anisette::remote_v3::ANISETTE_STATE_KEY;
use isideload::dev::certificates::{CertificatesApi, DevelopmentCertificate};
use isideload::dev::developer_session::DeveloperSession;
use isideload::dev::teams::TeamsApi;
use isideload::util::storage::SideloadingStorage;
use rsa::pkcs1::EncodeRsaPublicKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::RsaPrivateKey;
use unicode_width::UnicodeWidthStr;
use x509_cert::der::Decode;
use x509_cert::Certificate;

use crate::config;
use crate::credentials;
use crate::errors;
use crate::interact::Interact;
use crate::login;
use crate::style::green;
use crate::vault::VaultStorage;
/// Same machine name `sign` uses when requesting / matching certificates.
const MACHINE_NAME: &str = "muxdrome";

/// A development certificate row for GUI display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateInfo {
    pub team_name: String,
    pub team_id: String,
    pub cn_id: String,
    pub name: String,
    pub machine_name: String,
    pub serial_number: String,
    pub is_local: bool,
}

/// List development certificates for the configured Apple ID without prompting.
/// Returns an error if there is no logged-in account or the login fails.
pub async fn list_certs() -> Result<Vec<CertificateInfo>> {
    let (path, cfg) = config::load()?;
    let email = cfg
        .apple_id
        .clone()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("no apple_id configured; run muxdrome connect first"))?;

    let password_key = credentials::password_key(&email);
    let cert_key = credentials::cert_key(&email);
    VaultStorage::muxdrome().warmup(&[
        password_key.as_str(),
        ANISETTE_STATE_KEY,
        cert_key.as_str(),
    ])?;

    let Some(password) = credentials::load_password(&email)? else {
        return Err(anyhow!("{}", errors::NOT_LOGGED_IN));
    };

    let anisette_url = cfg
        .anisette_url
        .filter(|value| !value.is_empty())
        .unwrap_or_default();

    // Use a no-op Interact since we already have the password from keychain.
    struct NoopInteract;
    impl Interact for NoopInteract {
        fn say(&self, _line: &str) {}
        fn ask(&self, _prompt: &str) -> Result<String> {
            bail!("unexpected prompt")
        }
        fn prompt_password(&self, _email: &str) -> Result<String> {
            bail!("unexpected password prompt")
        }
        fn two_factor(
            &self,
            _params: isideload::auth::apple_account::TwoFactorCallbackParams,
        ) -> Result<isideload::auth::apple_account::TwoFactorCallbackResponse, crate::Report>
        {
            Ok(isideload::auth::apple_account::TwoFactorCallbackResponse::Abort)
        }
        fn max_certs(
            &self,
            _certs: Vec<DevelopmentCertificate>,
        ) -> Result<Option<Vec<String>>, crate::Report> {
            Ok(None)
        }
        fn warn_install_skipped(&self, _reason: &str, _kept: &std::path::Path) {}
        fn report_error(&self, _message: &str) {}
        fn choose_connect_account(
            &self,
            _current: Option<&str>,
            _accounts: &[String],
        ) -> Result<String> {
            bail!("unexpected account prompt")
        }
        fn choose_existing_account(
            &self,
            current: Option<&str>,
            accounts: &[String],
        ) -> Result<String> {
            if let Some(current) = current {
                if accounts.iter().any(|a| a.eq_ignore_ascii_case(current)) {
                    return Ok(current.to_string());
                }
            }
            if let [account] = accounts {
                return Ok(account.clone());
            }
            bail!("unexpected account selection prompt")
        }
        fn choose_anisette_url(
            &self,
            _configured: Option<&str>,
            _suggestions: &[&str],
            _extras: &[String],
        ) -> Result<String> {
            bail!("unexpected anisette prompt")
        }
    }

    let mut account = login::attempt_login(
        &email,
        &anisette_url,
        &password,
        Arc::new(NoopInteract),
        Some(&path),
    )
    .await
    .map_err(|err| anyhow!("login failed: {err}"))?;
    drop(password);

    let mut session = DeveloperSession::from_account(&mut account)
        .await
        .map_err(map_certs_error)?;
    let teams = session.list_teams().await.map_err(map_certs_error)?;
    let team = teams
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("no developer teams available for {email}"))?;
    let team_name = team.name.as_deref().unwrap_or("unnamed").to_string();
    let team_id = team.team_id.clone();

    let certs = session
        .list_ios_certs(&team)
        .await
        .map_err(map_certs_error)?;

    let local_public_key = load_local_public_key_der(&email)?;

    let mut result = Vec::with_capacity(certs.len());
    for cert in &certs {
        let matched = cert_matches_local(cert, local_public_key.as_deref());
        result.push(CertificateInfo {
            team_name: team_name.clone(),
            team_id: team_id.clone(),
            cn_id: cn_short_id(cert).unwrap_or_else(|| "-".to_string()),
            name: cert.name.as_deref().unwrap_or("unnamed").to_string(),
            machine_name: cert.machine_name.as_deref().unwrap_or("-").to_string(),
            serial_number: cert.serial_number.as_deref().unwrap_or("-").to_string(),
            is_local: matched,
        });
    }
    Ok(result)
}

/// Revoke a single development certificate by serial number for the configured
/// Apple ID without prompting. Returns an error if login fails or the
/// certificate cannot be revoked.
pub async fn revoke_cert_by_serial(serial_number: &str) -> Result<()> {
    let (path, cfg) = config::load()?;
    let email = cfg
        .apple_id
        .clone()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("no apple_id configured; run muxdrome connect first"))?;

    let password_key = credentials::password_key(&email);
    let cert_key = credentials::cert_key(&email);
    VaultStorage::muxdrome().warmup(&[
        password_key.as_str(),
        ANISETTE_STATE_KEY,
        cert_key.as_str(),
    ])?;

    let Some(password) = credentials::load_password(&email)? else {
        return Err(anyhow!("{}", errors::NOT_LOGGED_IN));
    };

    let anisette_url = cfg
        .anisette_url
        .filter(|value| !value.is_empty())
        .unwrap_or_default();

    struct NoopInteract;
    impl Interact for NoopInteract {
        fn say(&self, _line: &str) {}
        fn ask(&self, _prompt: &str) -> Result<String> {
            bail!("unexpected prompt")
        }
        fn prompt_password(&self, _email: &str) -> Result<String> {
            bail!("unexpected password prompt")
        }
        fn two_factor(
            &self,
            _params: isideload::auth::apple_account::TwoFactorCallbackParams,
        ) -> Result<isideload::auth::apple_account::TwoFactorCallbackResponse, crate::Report>
        {
            Ok(isideload::auth::apple_account::TwoFactorCallbackResponse::Abort)
        }
        fn max_certs(
            &self,
            _certs: Vec<DevelopmentCertificate>,
        ) -> Result<Option<Vec<String>>, crate::Report> {
            Ok(None)
        }
        fn warn_install_skipped(&self, _reason: &str, _kept: &std::path::Path) {}
        fn report_error(&self, _message: &str) {}
        fn choose_connect_account(
            &self,
            _current: Option<&str>,
            _accounts: &[String],
        ) -> Result<String> {
            bail!("unexpected account prompt")
        }
        fn choose_existing_account(
            &self,
            current: Option<&str>,
            accounts: &[String],
        ) -> Result<String> {
            if let Some(current) = current {
                if accounts.iter().any(|a| a.eq_ignore_ascii_case(current)) {
                    return Ok(current.to_string());
                }
            }
            if let [account] = accounts {
                return Ok(account.clone());
            }
            bail!("unexpected account selection prompt")
        }
        fn choose_anisette_url(
            &self,
            _configured: Option<&str>,
            _suggestions: &[&str],
            _extras: &[String],
        ) -> Result<String> {
            bail!("unexpected anisette prompt")
        }
    }

    let serial = serial_number.trim().to_string();
    if serial.is_empty() {
        bail!("certificate serial number is empty");
    }

    let mut account = login::attempt_login(
        &email,
        &anisette_url,
        &password,
        Arc::new(NoopInteract),
        Some(&path),
    )
    .await
    .map_err(|err| anyhow!("login failed: {err}"))?;
    drop(password);

    let mut session = DeveloperSession::from_account(&mut account)
        .await
        .map_err(map_certs_error)?;
    let teams = session.list_teams().await.map_err(map_certs_error)?;
    let team = teams
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("no developer teams available for {email}"))?;

    // Find the certificate to check if it is the local one before revoking.
    let certs = session
        .list_ios_certs(&team)
        .await
        .map_err(map_certs_error)?;
    let local_public_key = load_local_public_key_der(&email)?;
    let target = certs
        .iter()
        .find(|cert| {
            cert.serial_number
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| s == serial)
        })
        .cloned();
    let revoked_local = target
        .as_ref()
        .is_some_and(|cert| cert_matches_local(cert, local_public_key.as_deref()));

    session
        .revoke_development_cert(&team, &serial, None)
        .await
        .map_err(map_certs_error)?;

    // Clear the local private key only if its matching certificate was revoked.
    if revoked_local {
        let _ = VaultStorage::muxdrome().delete(&cert_key);
    }

    Ok(())
}

pub async fn run(io: Arc<dyn Interact>) -> Result<()> {
    run_with_options(io, false).await
}

/// List all iOS development certificates, prompt the user to select by number,
/// and revoke the chosen ones on Apple's portal after confirmation.
pub async fn revoke(io: Arc<dyn Interact>) -> Result<()> {
    run_with_options(io, true).await
}

async fn run_with_options(io: Arc<dyn Interact>, revoke_mode: bool) -> Result<()> {
    let (path, cfg) = config::load()?;
    log::info!("config path {}", green(path.display()));

    let email = login::choose_existing_account(&path, &cfg, io.as_ref())?;
    log::info!("using apple_id {}", green(&email));

    // One vault unlock for password, Anisette, and the development-cert key.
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
    log::info!("using keychain password for {}", green(&email));

    let anisette_url = cfg
        .anisette_url
        .filter(|value| !value.is_empty())
        .unwrap_or_default();
    let anisette_provider = cfg.anisette.unwrap_or(config::Anisette::RemoteV3);
    log::info!("anisette_provider {}", green(anisette_provider));
    log::info!("using anisette_url {}", green(&anisette_url));

    let mut account = match login::attempt_login(
        &email,
        &anisette_url,
        &password,
        io.clone(),
        Some(&path),
    )
    .await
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
        .map_err(map_certs_error)?;
    let teams = session.list_teams().await.map_err(map_certs_error)?;
    let team = teams
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("no developer teams available for {email}"))?;
    let team_name = team.name.as_deref().unwrap_or("unnamed").to_string();
    let team_id = team.team_id.clone();

    let certs = session
        .list_ios_certs(&team)
        .await
        .map_err(map_certs_error)?;

    let local_public_key = load_local_public_key_der(&email)?;

    if certs.is_empty() {
        log::info!(
            "{}",
            green(format!(
                "no iOS development certificates for team {team_name} ({team_id})"
            ))
        );
        return Ok(());
    }

    let mut rows = Vec::with_capacity(certs.len());
    for (index, cert) in certs.iter().enumerate() {
        let matched = cert_matches_local(cert, local_public_key.as_deref());
        rows.push(vec![
            (index + 1).to_string(),
            team_name.clone(),
            team_id.clone(),
            cn_short_id(cert).unwrap_or_else(|| "-".to_string()),
            cert.name.as_deref().unwrap_or("unnamed").to_string(),
            cert.machine_name.as_deref().unwrap_or("-").to_string(),
            cert.serial_number.as_deref().unwrap_or("-").to_string(),
            if matched { "yes" } else { "no" }.to_string(),
        ]);
    }
    let table = render_certs_table(&rows);
    log::info!(
        "{} development certificate(s) for team {team_name} ({team_id}):\n{table}",
        certs.len()
    );

    if !revoke_mode {
        return Ok(());
    }

    log::warn!(
        "revoking a certificate will immediately invalidate every app signed with it; \
device registrations on team {team_id} are not affected and you can re-sign afterwards"
    );
    let labels: Vec<String> = certs
        .iter()
        .enumerate()
        .map(|(index, cert)| {
            let name = cert.name.as_deref().unwrap_or("unnamed");
            let machine = cert.machine_name.as_deref().unwrap_or("-");
            let serial = cert.serial_number.as_deref().unwrap_or("-");
            let local = if cert_matches_local(cert, local_public_key.as_deref()) {
                " [local]"
            } else {
                ""
            };
            format!("#{} {name} ({machine}, serial {serial}){local}", index + 1)
        })
        .collect();
    let chosen_indices = io.select_certs_to_revoke(&labels)?;
    if chosen_indices.is_empty() {
        log::info!("cancelled; no certificates were revoked");
        return Ok(());
    }

    let targets: Vec<(usize, String)> = chosen_indices
        .into_iter()
        .filter_map(|idx| {
            certs[idx]
                .serial_number
                .as_deref()
                .map(str::trim)
                .filter(|serial| !serial.is_empty())
                .map(|serial| (idx, serial.to_string()))
        })
        .collect();
    if targets.is_empty() {
        bail!("selected certificate(s) have no revocable serial number");
    }

    let answer = io.ask(&format!(
        "Revoke {} selected development certificate(s) for {email}? [y/N] ",
        targets.len()
    ))?;
    if !confirm_revoke(&answer) {
        log::info!("cancelled; no certificates were revoked");
        return Ok(());
    }

    let mut revoked_local = false;
    for (pos, (idx, serial)) in targets.iter().enumerate() {
        log::info!(
            "revoking certificate {}/{} (#{} serial {serial})",
            pos + 1,
            targets.len(),
            idx + 1
        );
        session
            .revoke_development_cert(&team, serial, None)
            .await
            .map_err(map_certs_error)?;
        if cert_matches_local(&certs[*idx], local_public_key.as_deref()) {
            revoked_local = true;
        }
    }

    // Clear the local private key only if its matching certificate was revoked.
    if revoked_local {
        let _ = VaultStorage::muxdrome().delete(&cert_key);
    }

    log::info!(
        "revoked {} development certificate(s); run muxdrome sign to issue a new certificate and re-sign your apps",
        targets.len()
    );
    Ok(())
}

fn confirm_revoke(answer: &str) -> bool {
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

const CERTS_HEADERS: [&str; 8] = [
    "#", "team", "team_id", "cn_id", "name", "machine", "serial", "local",
];
const LOCAL_COLUMN: usize = 7;

/// Multi-column ANSI box table for certificate rows.
fn render_certs_table(rows: &[Vec<String>]) -> String {
    const RESET: &str = "\x1b[0m";
    const BOLD: &str = "\x1b[1m";
    const DIM: &str = "\x1b[2m";
    const CYAN: &str = "\x1b[36m";

    let cols = CERTS_HEADERS.len();
    let mut widths = vec![0usize; cols];
    for (i, header) in CERTS_HEADERS.iter().enumerate() {
        widths[i] = display_width(header);
    }
    for row in rows {
        for (i, cell) in row.iter().enumerate().take(cols) {
            widths[i] = widths[i].max(display_width(cell));
        }
    }

    let rule = |left: &str, mid: &str, right: &str| -> String {
        let mut line = String::from(left);
        for (i, width) in widths.iter().enumerate() {
            if i > 0 {
                line.push_str(mid);
            }
            line.push('─');
            line.push_str(&"─".repeat(*width));
            line.push('─');
        }
        line.push_str(right);
        line
    };

    let mut out = String::new();
    out.push_str(DIM);
    out.push_str(&rule("┌", "┬", "┐"));
    out.push_str(RESET);
    out.push('\n');

    out.push_str(DIM);
    out.push('│');
    out.push_str(RESET);
    for (i, header) in CERTS_HEADERS.iter().enumerate() {
        out.push(' ');
        out.push_str(BOLD);
        out.push_str(CYAN);
        out.push_str(&pad_cell(header, widths[i]));
        out.push_str(RESET);
        out.push(' ');
        out.push_str(DIM);
        out.push('│');
        out.push_str(RESET);
    }
    out.push('\n');

    out.push_str(DIM);
    out.push_str(&rule("├", "┼", "┤"));
    out.push_str(RESET);
    out.push('\n');

    for row in rows {
        out.push_str(DIM);
        out.push('│');
        out.push_str(RESET);
        for (i, cell) in row.iter().enumerate().take(cols) {
            let emphasize = i == LOCAL_COLUMN && cell == "yes";
            out.push(' ');
            if emphasize {
                out.push_str(BOLD);
            }
            out.push_str(&pad_cell(cell, widths[i]));
            if emphasize {
                out.push_str(RESET);
            }
            out.push(' ');
            out.push_str(DIM);
            out.push('│');
            out.push_str(RESET);
        }
        out.push('\n');
    }

    out.push_str(DIM);
    out.push_str(&rule("└", "┴", "┘"));
    out.push_str(RESET);
    out
}

fn pad_cell(text: &str, width: usize) -> String {
    let pad = width.saturating_sub(display_width(text));
    format!("{text}{}", " ".repeat(pad))
}

fn display_width(text: &str) -> usize {
    // CJK ideographs are two terminal columns; chars().count() mis-aligns tables.
    UnicodeWidthStr::width(text)
}

/// True when this is the certificate `sign` would reuse for `MACHINE_NAME`.
fn cert_matches_local(cert: &DevelopmentCertificate, local_public_key: Option<&[u8]>) -> bool {
    is_reusable_local_cert(
        cert.machine_name.as_deref(),
        cert_public_key_der(cert).as_deref(),
        local_public_key,
    )
}

/// Same criteria isideload uses when deciding to reuse a development cert.
fn is_reusable_local_cert(
    machine_name: Option<&str>,
    cert_public_key: Option<&[u8]>,
    local_public_key: Option<&[u8]>,
) -> bool {
    machine_name == Some(MACHINE_NAME)
        && cert_public_key.is_some()
        && cert_public_key == local_public_key
}

fn cert_public_key_der(cert: &DevelopmentCertificate) -> Option<Vec<u8>> {
    let x509 = parse_cert_der(cert)?;
    x509.tbs_certificate
        .subject_public_key_info
        .subject_public_key
        .as_bytes()
        .map(|bytes| bytes.to_vec())
}

fn parse_cert_der(cert: &DevelopmentCertificate) -> Option<Certificate> {
    let der = cert.cert_content.as_ref()?.as_ref();
    Certificate::from_der(der).ok()
}

/// Short ID in the leaf cert CN parentheses, e.g. `TJRPG4YGUV` from
/// `iPhone Developer: email@x.com (TJRPG4YGUV)`. Same value codesign shows
/// in Authority; distinct from `team_id`.
fn cn_short_id(cert: &DevelopmentCertificate) -> Option<String> {
    let x509 = parse_cert_der(cert)?;
    let subject = x509.tbs_certificate.subject.to_string();
    extract_cn_paren_id(&subject)
}

/// Parse `(SHORTID)` out of a subject DN or a bare CN / Authority string.
fn extract_cn_paren_id(subject_or_cn: &str) -> Option<String> {
    let cn = if let Some(idx) = subject_or_cn.find("CN=") {
        subject_or_cn[idx + 3..].split(',').next().unwrap_or("")
    } else {
        subject_or_cn
    };
    let open = cn.rfind('(')?;
    let close = cn[open + 1..].find(')')? + open + 1;
    let id = cn[open + 1..close].trim();
    if id.is_empty() {
        None
    } else {
        Some(id.to_string())
    }
}

/// Load the stored development private key and return its PKCS#1 public DER.
/// Missing key → `None` (do not generate a new one).
fn load_local_public_key_der(email: &str) -> Result<Option<Vec<u8>>> {
    let key = credentials::cert_key(email);
    let Some(encoded) = VaultStorage::muxdrome()
        .retrieve_data(&key)
        .map_err(|err| anyhow!("failed to read development private key: {err}"))?
    else {
        return Ok(None);
    };
    let private_key = RsaPrivateKey::from_pkcs8_der(&encoded)
        .map_err(|err| anyhow!("stored development private key is invalid: {err}"))?;
    let public_der = private_key
        .to_public_key()
        .to_pkcs1_der()
        .map_err(|err| anyhow!("failed to encode development public key: {err}"))?
        .as_bytes()
        .to_vec();
    Ok(Some(public_der))
}

fn map_certs_error(err: impl std::fmt::Display) -> anyhow::Error {
    crate::errors::map_classified(err, classify_certs_error, "certs detail")
}

fn classify_certs_error(text: &str) -> String {
    crate::errors::classify_certs_like(text)
        .unwrap_or_else(|| "failed to list development certificates".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_match_requires_machine_and_matching_key() {
        let local = b"public-key-bytes";
        assert!(is_reusable_local_cert(
            Some(MACHINE_NAME),
            Some(local),
            Some(local)
        ));
        assert!(!is_reusable_local_cert(
            Some("other"),
            Some(local),
            Some(local)
        ));
        assert!(!is_reusable_local_cert(
            Some(MACHINE_NAME),
            Some(b"other-key"),
            Some(local)
        ));
        assert!(!is_reusable_local_cert(
            Some(MACHINE_NAME),
            Some(local),
            None
        ));
        assert!(!is_reusable_local_cert(
            Some(MACHINE_NAME),
            None,
            Some(local)
        ));

        // Without cert_content the parsed key is missing → not a match.
        let cert = sample_cert(MACHINE_NAME);
        assert!(!cert_matches_local(&cert, Some(local)));
    }

    #[test]
    fn classify_keeps_sensitive_detail_out_of_user_message() {
        let message = classify_certs_error("anisette timeout while fetching");
        assert_eq!(message, crate::errors::ANISETTE_UNAVAILABLE);
        assert!(!message.contains("timeout"));
    }

    #[test]
    fn extract_cn_paren_id_from_subject_and_authority() {
        assert_eq!(
            extract_cn_paren_id(
                "CN=iPhone Developer: chunhui2001@gmail.com (TJRPG4YGUV),OU=Y2N8B86PXV,O=chunhui Zhang,C=US"
            )
            .as_deref(),
            Some("TJRPG4YGUV")
        );
        assert_eq!(
            extract_cn_paren_id("iPhone Developer: chunhui2001@gmail.com (TJRPG4YGUV)").as_deref(),
            Some("TJRPG4YGUV")
        );
        assert_eq!(extract_cn_paren_id("CN=no-parens-here,OU=TEAM"), None);
        assert_eq!(extract_cn_paren_id(""), None);
    }

    #[test]
    fn certs_table_has_headers_and_local_yes() {
        let rows = [vec![
            "1".into(),
            "张 春晖".into(),
            "Y2N8B86PXV".into(),
            "TJRPG4YGUV".into(),
            "iOS Development: Example".into(),
            "muxdrome".into(),
            "3BFF265388B5CAFE01".into(),
            "yes".into(),
        ]];
        let table = render_certs_table(&rows);
        assert!(table.contains("team"), "{table}");
        assert!(table.contains("team_id"), "{table}");
        assert!(table.contains("cn_id"), "{table}");
        assert!(table.contains("name"), "{table}");
        assert!(table.contains("machine"), "{table}");
        assert!(table.contains("serial"), "{table}");
        assert!(table.contains("local"), "{table}");
        assert!(table.contains("Y2N8B86PXV"), "{table}");
        assert!(table.contains("TJRPG4YGUV"), "{table}");
        assert!(table.contains("muxdrome"), "{table}");
        assert!(table.contains("3BFF265388B5CAFE01"), "{table}");
        assert!(table.contains("yes"), "{table}");
        assert!(table.contains('┌'), "{table}");
    }

    #[test]
    fn display_width_counts_cjk_as_double() {
        assert_eq!(display_width("abc"), 3);
        assert_eq!(display_width("张"), 2);
        assert_eq!(display_width("张 春晖"), 2 + 1 + 2 + 2);
        assert_eq!(
            display_width("iOS Development: 张 春晖"),
            "iOS Development: ".chars().count() + 7
        );
    }

    #[test]
    fn certs_table_pads_cjk_name_to_header_rule() {
        let rows = [vec![
            "1".into(),
            "张 春晖".into(),
            "Y2N8B86PXV".into(),
            "TJRPG4YGUV".into(),
            "iOS Development: 张 春晖".into(),
            "muxdrome".into(),
            "3BFF265388B5CAFE01".into(),
            "yes".into(),
        ]];
        let table = render_certs_table(&rows);
        // Each data row's visible border length should match the header rule.
        let lines: Vec<&str> = table.lines().collect();
        let top = strip_ansi(lines[0]);
        let header = strip_ansi(lines[1]);
        let data = strip_ansi(lines[3]);
        assert_eq!(
            display_width(&top),
            display_width(&header),
            "{top}\n{header}"
        );
        assert_eq!(
            display_width(&header),
            display_width(&data),
            "{header}\n{data}"
        );
    }

    #[test]
    fn confirm_revoke_defaults_to_no() {
        assert!(!confirm_revoke(""));
        assert!(!confirm_revoke("n"));
        assert!(!confirm_revoke("no"));
        assert!(!confirm_revoke("other"));
        assert!(confirm_revoke("y"));
        assert!(confirm_revoke("Y"));
        assert!(confirm_revoke(" yes "));
    }

    #[test]
    fn parse_revoke_selection_handles_numbers_all_and_empty() {
        use crate::interact::parse_revoke_selection;
        assert_eq!(parse_revoke_selection("", 3).unwrap(), Vec::<usize>::new());
        assert_eq!(parse_revoke_selection("all", 3).unwrap(), vec![0, 1, 2]);
        assert_eq!(parse_revoke_selection("2, 1, 2", 3).unwrap(), vec![1, 0]);
        assert!(parse_revoke_selection("0", 3).is_err());
        assert!(parse_revoke_selection("4", 3).is_err());
        assert!(parse_revoke_selection("abc", 3).is_err());
    }

    fn strip_ansi(text: &str) -> String {
        let mut out = String::new();
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\u{1b}' {
                while chars.next().is_some_and(|c| c != 'm') {}
                continue;
            }
            out.push(ch);
        }
        out
    }

    fn sample_cert(machine: &str) -> DevelopmentCertificate {
        DevelopmentCertificate {
            name: Some("iPhone Developer: Example".into()),
            certificate_id: Some("ABC".into()),
            serial_number: Some("DEADBEEFCAFE".into()),
            machine_id: Some("MACHINE".into()),
            machine_name: Some(machine.into()),
            cert_content: None,
            certificate_platform: Some("ios".into()),
            certificate_type: None,
            status: Some("Issued".into()),
            status_code: Some(0),
            expiration_date: None,
        }
    }
}
