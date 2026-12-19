//! Apple ID connect with injectable 2FA. Does not sign or install.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use isideload::anisette::remote_v3::RemoteV3AnisetteProvider;
use isideload::auth::apple_account::AppleAccount;
use isideload::dev::developer_session::DeveloperSession;
use isideload::dev::teams::{DeveloperTeam, TeamsApi};

use crate::config;
use crate::interact::Interact;
use crate::style::green;
use crate::vault::{VaultStorage, KEYCHAIN_SERVICE};

const ANISETTE_PROBE_TIMEOUT: Duration = Duration::from_secs(8);

/// Backoff delays when `attempt_login` fails with `ANISETTE_UNAVAILABLE`.
/// Total attempts = 1 + len (3 attempts: immediate, +2s, +4s).
const ANISETTE_RETRY_BACKOFFS: &[Duration] = &[Duration::from_secs(2), Duration::from_secs(4)];

/// Suggested remote-v3 servers (same order as config.example.toml).
/// Not used automatically; connect always asks the user to keep, pick, or type.
const SUGGESTED_ANISETTE_URLS: &[&str] = &[
    "https://mac-ani.jkcoxson.com",
    "https://ani.iloader.app",
    "https://ani3.stikstore.app",
    "https://new.ani.sidestore.io",
];

/// Suggested remote-v3 servers for CLI menus and GUI pickers.
pub fn suggested_anisette_urls() -> &'static [&'static str] {
    SUGGESTED_ANISETTE_URLS
}

pub async fn run(io: Arc<dyn Interact>) -> Result<()> {
    let (path, config) = config::load()?;
    log::info!("config path {}", green(path.display()));

    let email = resolve_apple_id(&path, &config, io.as_ref())?;
    log::info!("using apple_id {}", green(&email));
    connect_account(&path, &config, &email, io).await
}

/// Connect an already chosen Apple ID (password / Anisette / 2FA). Used by `connect` and `sign`.
pub async fn connect_account(
    path: &std::path::Path,
    config: &config::Config,
    email: &str,
    io: Arc<dyn Interact>,
) -> Result<()> {
    // isideload does not persist Apple sessions; reuse keychain password instead.
    let mut used_keychain_password = crate::credentials::load_password(email)?.is_some();
    // Config key is still `anisette`; log the clearer name used in docs.
    let anisette_provider = config.anisette.unwrap_or(config::Anisette::RemoteV3);
    log::info!("anisette_provider {}", green(anisette_provider));
    let anisette_url = resolve_anisette_url_for_login(
        path,
        config.anisette_url.clone(),
        used_keychain_password,
        io.as_ref(),
    )
    .await?;
    log::info!("using anisette_url {}", green(&anisette_url));

    let mut password = crate::credentials::resolve_password(email, io.as_ref())?;

    let mut account = loop {
        match attempt_login(email, &anisette_url, &password, io.clone()).await {
            Ok(account) => break account,
            Err(err) if looks_like_password_rejection(&err) => {
                log::error!("{err}");
                io.report_error(&err);
                if used_keychain_password {
                    log::info!("keychain password rejected; clearing it and prompting again");
                    let _ = crate::credentials::delete_password(email)?;
                    used_keychain_password = false;
                } else {
                    log::info!("password rejected; enter again (empty to cancel)");
                }
                password = io.prompt_password(email)?;
            }
            Err(err) => {
                log::error!("{err}");
                return Err(anyhow!(err));
            }
        }
    };

    if let Err(err) = crate::credentials::save_password(email, &password) {
        log::warn!("Apple ID account connect ok but could not save password to keychain: {err}");
    } else if !used_keychain_password {
        log::info!(
            "saved password to keychain service {}",
            green(KEYCHAIN_SERVICE)
        );
    }
    drop(password);

    let mut session = DeveloperSession::from_account(&mut account)
        .await
        .map_err(map_login_error)?;
    let teams = session.list_teams().await.map_err(map_login_error)?;
    if teams.is_empty() {
        bail!("Apple ID account connect succeeded but no developer teams were returned");
    }
    for team in &teams {
        log_team(team);
    }
    Ok(())
}

pub async fn attempt_login(
    email: &str,
    anisette_url: &str,
    password: &str,
    io: Arc<dyn Interact>,
) -> Result<AppleAccount, String> {
    retry_anisette_with_backoff(anisette_url, ANISETTE_RETRY_BACKOFFS, || {
        attempt_login_once(email, anisette_url, password, io.clone())
    })
    .await
}

async fn attempt_login_once(
    email: &str,
    anisette_url: &str,
    password: &str,
    io: Arc<dyn Interact>,
) -> Result<AppleAccount, String> {
    let provider = RemoteV3AnisetteProvider::new(
        anisette_url,
        Box::new(VaultStorage::muxdrome()),
        "0".to_string(),
    )
    .map_err(|err| {
        let detail = err.to_string();
        log::debug!("connect provider detail: {detail}");
        classify_login_error(&detail)
    })?;

    AppleAccount::builder(email)
        .anisette_provider(provider)
        .login(password, move |params| {
            let io = io.clone();
            async move { io.two_factor(params) }
        })
        .await
        .map_err(|err| {
            let detail = err.to_string();
            log::debug!("connect detail: {detail}");
            classify_login_error(&detail)
        })
}

async fn retry_anisette_with_backoff<T, F, Fut>(
    anisette_url: &str,
    backoffs: &[Duration],
    mut op: F,
) -> Result<T, String>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let total = backoffs.len() + 1;
    let mut attempt = 1;
    loop {
        match op().await {
            Ok(value) => return Ok(value),
            Err(err) if err == crate::errors::ANISETTE_UNAVAILABLE => {
                if let Some(&delay) = backoffs.get(attempt - 1) {
                    log::warn!(
                        "Anisette unavailable at {anisette_url} (attempt {attempt}/{total}); \
retrying in {}s",
                        delay.as_secs()
                    );
                    tokio::time::sleep(delay).await;
                    attempt += 1;
                    continue;
                }
                return Err(anisette_unavailable_with_alternatives(anisette_url));
            }
            Err(err) => return Err(err),
        }
    }
}

/// Suggested Anisette URLs excluding `current_url` (case-insensitive, ignoring trailing `/`).
pub fn alternative_anisette_urls(current_url: &str) -> Vec<&'static str> {
    let current = current_url.trim().trim_end_matches('/');
    SUGGESTED_ANISETTE_URLS
        .iter()
        .copied()
        .filter(|url| !url.trim_end_matches('/').eq_ignore_ascii_case(current))
        .collect()
}

pub fn anisette_unavailable_with_alternatives(current_url: &str) -> String {
    let alternatives = alternative_anisette_urls(current_url);
    if alternatives.is_empty() {
        return crate::errors::ANISETTE_UNAVAILABLE.to_string();
    }
    let mut out = String::from(crate::errors::ANISETTE_UNAVAILABLE);
    out.push_str("\nalternative Anisette URLs (switch via `muxdrome connect` or config.toml):");
    for url in alternatives {
        out.push_str("\n  - ");
        out.push_str(url);
    }
    out
}

pub fn looks_like_password_rejection(message: &str) -> bool {
    crate::errors::looks_like_password_rejection(message)
}

fn resolve_apple_id(
    path: &std::path::Path,
    cfg: &config::Config,
    io: &dyn Interact,
) -> Result<String> {
    let current = cfg.apple_id.clone();
    let accounts = &cfg.accounts;

    log_account_list(current.as_deref(), accounts);

    let chosen = io.choose_connect_account(current.as_deref(), accounts)?;
    if chosen.is_empty() {
        bail!("Apple ID email is empty");
    }

    if current.as_deref() != Some(chosen.as_str()) || !accounts.iter().any(|item| item == &chosen) {
        config::set_current_account(path, &chosen)?;
        log::info!("updated accounts in {}", green(path.display()));
    }
    Ok(chosen)
}

/// Pick a configured account for `certs` / `sign`. Does not accept new emails.
///
/// Multiple accounts → menu (Enter keeps current). One account → use it.
/// Switching updates `apple_id` / `accounts` like `connect`.
pub fn choose_existing_account(
    path: &std::path::Path,
    cfg: &config::Config,
    io: &dyn Interact,
) -> Result<String> {
    let current = cfg.apple_id.as_deref().filter(|value| !value.is_empty());
    let accounts = known_accounts(current, &cfg.accounts);
    log_account_list(current, &accounts);

    if accounts.is_empty() {
        bail!(
            "no accounts in config.toml; run muxdrome connect first to connect an Apple ID account"
        );
    }

    let chosen = if accounts.len() == 1 {
        accounts[0].clone()
    } else {
        io.choose_existing_account(current, &accounts)?
    };

    if current != Some(chosen.as_str()) {
        config::set_current_account(path, &chosen)?;
        log::info!(
            "updated apple_id to {} in {}",
            green(&chosen),
            green(path.display())
        );
    }
    Ok(chosen)
}

fn log_account_list(current: Option<&str>, accounts: &[String]) {
    match current {
        Some(email) => log::info!("apple_id {}", green(email)),
        None => log::info!("apple_id not set"),
    }
    if accounts.is_empty() {
        log::info!("accounts (none)");
    } else {
        log::info!("accounts {}", green(accounts.join(", ")));
    }
}

/// Current account first (if set), then the rest of `accounts` without duplicates.
fn known_accounts(current: Option<&str>, accounts: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(email) = current {
        out.push(email.to_string());
    }
    for email in accounts {
        if email.is_empty() {
            continue;
        }
        if !out.iter().any(|item| item == email) {
            out.push(email.clone());
        }
    }
    out
}

async fn resolve_anisette_url_for_login(
    path: &std::path::Path,
    configured: Option<String>,
    skip_menu_if_configured: bool,
    io: &dyn Interact,
) -> Result<String> {
    match configured.as_deref() {
        Some(current) => log::info!("anisette_url {}", green(current)),
        None => log::info!("anisette_url not set"),
    }

    // Consecutive login with a keychain password: keep the configured URL and
    // only probe it. Fall back to the chooser if probe fails or URL is missing.
    if skip_menu_if_configured {
        if let Some(current) = configured.as_deref() {
            match probe_anisette_url(current).await {
                Ok(()) => {
                    log::info!("keeping anisette_url (keychain password present)");
                    return Ok(current.to_string());
                }
                Err(err) => {
                    log::error!("{err}");
                    log::info!("configured anisette_url failed; choose another");
                }
            }
        }
    }

    resolve_anisette_url(path, configured, io).await
}

async fn resolve_anisette_url(
    path: &std::path::Path,
    configured: Option<String>,
    io: &dyn Interact,
) -> Result<String> {
    loop {
        let chosen = prompt_anisette_url_choice(configured.as_deref(), io)?;
        match probe_anisette_url(&chosen).await {
            Ok(()) => {
                if configured.as_deref() != Some(chosen.as_str()) {
                    config::set_anisette_url(path, &chosen)?;
                    log::info!("updated anisette_url in {}", green(path.display()));
                    log::info!(
                        "switching anisette servers usually needs a fresh device identity; run muxdrome quit if connect fails"
                    );
                }
                return Ok(chosen);
            }
            Err(err) => {
                log::error!("{err}");
                io.report_error(&err.to_string());
                io.say("Choose another anisette_url.");
            }
        }
    }
}

fn prompt_anisette_url_choice(configured: Option<&str>, io: &dyn Interact) -> Result<String> {
    io.choose_anisette_url(configured, SUGGESTED_ANISETTE_URLS)
}

fn anisette_client_info_url(base: &str) -> String {
    format!("{}/v3/client_info", base.trim_end_matches('/'))
}

/// Live check: GET /v3/client_info must return HTTP 2xx JSON with client_info.
pub async fn probe_anisette_url(base: &str) -> Result<()> {
    let probe = anisette_client_info_url(base);
    log::info!("checking anisette_url {}", green(&probe));

    let client = reqwest::Client::builder()
        .timeout(ANISETTE_PROBE_TIMEOUT)
        .build()
        .map_err(|err| anyhow!("failed to build HTTP client: {err}"))?;

    log_curl(&format!("curl -X GET '{}'", probe.replace('\'', "'\\''")));
    let response = client
        .get(&probe)
        .send()
        .await
        .map_err(|err| anyhow!("anisette_url is unreachable ({probe}): {err}"))?;
    let status = response.status();
    log_curl(&format!("<- HTTP {status} {probe}"));
    if !status.is_success() {
        bail!("anisette_url returned HTTP {status} for {probe}");
    }

    let body: serde_json::Value = response
        .json()
        .await
        .map_err(|err| anyhow!("anisette_url did not return JSON from {probe}: {err}"))?;
    if body.get("client_info").and_then(|v| v.as_str()).is_none() {
        bail!("anisette_url JSON from {probe} is missing client_info");
    }

    log::info!("anisette_url ok");
    Ok(())
}

/// Same switch as isideload GrandSlam curl logs: `MUXDROME_CURL_LOG` / `ISIDELOAD_CURL_LOG`
/// promote to `info`; otherwise `debug`.
fn log_curl(line: &str) {
    if std::env::var_os("MUXDROME_CURL_LOG").is_some()
        || std::env::var_os("ISIDELOAD_CURL_LOG").is_some()
    {
        log::info!("{line}");
    } else {
        log::debug!("{line}");
    }
}

fn log_team(team: &DeveloperTeam) {
    let name = team.name.as_deref().unwrap_or("unnamed");
    log::info!("team {} id {}", green(name), green(&team.team_id));
}

/// Terminal / GUI 2FA prompt body. Front-ends call this from [`Interact::two_factor`].
pub fn two_factor_prompt(
    io: &dyn Interact,
    params: isideload::auth::apple_account::TwoFactorCallbackParams,
) -> Result<isideload::auth::apple_account::TwoFactorCallbackResponse, rootcause::Report> {
    use isideload::auth::apple_account::TwoFactorCallbackResponse;

    if let Some(err) = params.last_error.as_deref() {
        log::error!("verification code incorrect");
        log::debug!("2FA rejection detail: {err}");
        prompt_2fa_options(io, &params);
        // ask() both prints and reads; keep the same prompt strings as before.
    } else if params.unknown {
        log::error!("verification code incorrect; choose another 2FA method");
        prompt_2fa_options(io, &params);
    } else {
        log::info!("{}", two_factor_wait_message(&params));
        prompt_2fa_options(io, &params);
    }

    let trimmed = match io.ask(two_factor_input_prompt(&params)) {
        Ok(value) => value,
        Err(_) => {
            log::error!("failed to read 2FA input; run muxdrome connect again");
            return Ok(TwoFactorCallbackResponse::Abort);
        }
    };
    if trimmed.is_empty() {
        log::error!("no 2FA input entered; run muxdrome connect again");
        return Ok(TwoFactorCallbackResponse::Abort);
    }
    if trimmed.eq_ignore_ascii_case("d") {
        return Ok(TwoFactorCallbackResponse::SendToDevices);
    }
    if trimmed.eq_ignore_ascii_case("r") && !params.unknown {
        return Ok(TwoFactorCallbackResponse::ResendCode);
    }
    if let Some(rest) = trimmed
        .strip_prefix('p')
        .or_else(|| trimmed.strip_prefix('P'))
    {
        if let Ok(id) = rest.parse::<u32>() {
            return Ok(TwoFactorCallbackResponse::SendSms(id));
        }
    }
    Ok(TwoFactorCallbackResponse::SubmitCode(trimmed))
}

/// User-facing wait line for a 2FA prompt. Front-ends reuse this copy.
pub fn two_factor_wait_message(
    params: &isideload::auth::apple_account::TwoFactorCallbackParams,
) -> String {
    if params.sms {
        let number = params
            .selected_number_id
            .and_then(|id| {
                params
                    .numbers
                    .iter()
                    .find(|n| n.id == id)
                    .map(|n| n.number_with_dial_code.as_str())
            })
            .unwrap_or("your phone");
        format!("waiting for SMS code sent to {number}")
    } else {
        "waiting for code on your trusted Apple devices".to_string()
    }
}

fn two_factor_input_prompt(
    params: &isideload::auth::apple_account::TwoFactorCallbackParams,
) -> &'static str {
    if params.unknown {
        "6-digit code, or command (d / pN): "
    } else if params.sms {
        "6-digit code, or command (d / pN / r): "
    } else {
        "6-digit code, or command (pN / r): "
    }
}

fn prompt_2fa_options(
    io: &dyn Interact,
    params: &isideload::auth::apple_account::TwoFactorCallbackParams,
) {
    io.say("Commands (not the code itself):");
    if !params.numbers.is_empty() {
        io.say("  pN  send SMS instead, e.g. p1 →");
        for number in &params.numbers {
            io.say(&format!(
                "      p{} {}",
                number.id, number.number_with_dial_code
            ));
        }
    }
    if params.sms || params.unknown {
        io.say("  d   send to trusted Apple devices instead");
    }
    if !params.unknown {
        if params.sms {
            io.say("  r   resend the SMS to the same number");
        } else {
            io.say("  r   resend to trusted Apple devices");
        }
    }
}

fn map_login_error(err: impl std::fmt::Display) -> anyhow::Error {
    let detail = err.to_string();
    let message = classify_login_error(&detail);
    log::error!("{message}");
    log::debug!("connect detail: {detail}");
    anyhow!(message)
}

fn classify_login_error(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if looks_like_anisette(&lower) {
        return crate::errors::ANISETTE_UNAVAILABLE.to_string();
    }
    if let Some(apple_message) = auth_error_message(text) {
        return format!("Apple ID password or account rejected: {apple_message}");
    }
    if crate::errors::looks_like_verification(&lower) {
        return crate::errors::verification_failed("connect");
    }
    // Transient Apple / Anisette / network failures often land here; account
    // switches share one ani_state and can flake once before succeeding.
    "Apple ID account connect failed; retry, or run with RUST_LOG=debug for detail".to_string()
}

fn auth_error_message(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim().trim_start_matches(['●', '│', '╰', '├', ' ']);
        let lower = trimmed.to_ascii_lowercase();
        let prefix_len = if lower.starts_with("auth error") {
            "auth error".len()
        } else if lower.starts_with("authwithmessage") {
            "authwithmessage".len()
        } else {
            continue;
        };
        let message = trimmed[prefix_len..]
            .trim()
            .trim_start_matches(|ch: char| {
                ch.is_ascii_digit() || ch == '-' || ch == ':' || ch.is_whitespace()
            })
            .trim();
        if message.is_empty() {
            return Some("invalid Apple ID or password".to_string());
        }
        // Keep a single line; Apple messages can contain colons.
        return Some(message.replace(['\n', '\r'], " "));
    }
    None
}

fn looks_like_anisette(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("anisette")
        || lower.contains("provision")
        || lower.contains("get_headers")
        || lower.contains("client_info")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interact::normalize_anisette_url;

    #[test]
    fn normalize_adds_https_and_strips_slash() {
        assert_eq!(
            normalize_anisette_url("mac-ani.jkcoxson.com").unwrap(),
            "https://mac-ani.jkcoxson.com"
        );
        assert_eq!(
            normalize_anisette_url("https://ani.iloader.app/").unwrap(),
            "https://ani.iloader.app"
        );
    }

    #[test]
    fn normalize_rejects_empty() {
        let err = normalize_anisette_url("  ").unwrap_err();
        assert!(err.to_string().contains("empty"), "{err}");
    }

    #[test]
    fn client_info_probe_path() {
        assert_eq!(
            anisette_client_info_url("https://mac-ani.jkcoxson.com"),
            "https://mac-ani.jkcoxson.com/v3/client_info"
        );
        assert_eq!(
            anisette_client_info_url("https://mac-ani.jkcoxson.com/"),
            "https://mac-ani.jkcoxson.com/v3/client_info"
        );
    }

    #[tokio::test]
    async fn probe_rejects_unreachable_host() {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let err = probe_anisette_url("https://127.0.0.1:1").await.unwrap_err();
        let message = err.to_string();
        assert!(
            message.contains("unreachable") || message.contains("anisette_url"),
            "{message}"
        );
    }

    #[test]
    fn anisette_classifier_matches_provider_failures() {
        assert!(looks_like_anisette("Failed to get anisette data for login"));
        assert!(looks_like_anisette("error calling /v3/get_headers"));
        assert!(!looks_like_anisette("Auth error -20101: bad password"));
    }

    #[test]
    fn auth_errors_are_labeled_as_password_problems() {
        let message =
            classify_login_error("Auth error -20101: Your Apple ID or password is incorrect");
        assert!(message.contains("password"), "{message}");
        assert!(message.contains("incorrect"), "{message}");
        assert!(!message.contains("secret-value"), "{message}");
        assert!(!message.contains('\n'), "{message}");
    }

    #[test]
    fn auth_errors_from_report_trees_stay_one_line() {
        let report = "\
GrandSlam error during initial login request
 ● Auth error -1: Error while SRP initial authentication : Unexpected response from IDMS Server
";
        let message = classify_login_error(report);
        assert!(
            message.starts_with("Apple ID password or account rejected:"),
            "{message}"
        );
        assert!(
            message.contains("Unexpected response from IDMS Server"),
            "{message}"
        );
        assert!(!message.contains('●'), "{message}");
        assert_eq!(message.lines().count(), 1, "{message}");
    }

    #[test]
    fn known_accounts_puts_current_first_without_dupes() {
        let accounts = known_accounts(Some("a@ex.com"), &["b@ex.com".into(), "a@ex.com".into()]);
        assert_eq!(accounts, vec!["a@ex.com", "b@ex.com"]);
    }

    #[test]
    fn alternative_anisette_urls_excludes_current_url() {
        let alts = alternative_anisette_urls("https://ani.iloader.app/");
        assert!(!alts.contains(&"https://ani.iloader.app"));
        assert!(alts.contains(&"https://mac-ani.jkcoxson.com"));
        assert_eq!(alts.len(), SUGGESTED_ANISETTE_URLS.len() - 1);
    }

    #[tokio::test]
    async fn retry_anisette_succeeds_after_transient_failure() {
        let mut calls = 0usize;
        let backoffs = [Duration::from_millis(1), Duration::from_millis(1)];
        let result = retry_anisette_with_backoff("https://ani.iloader.app", &backoffs, || {
            calls += 1;
            let current = calls;
            async move {
                if current < 3 {
                    Err(crate::errors::ANISETTE_UNAVAILABLE.to_string())
                } else {
                    Ok("ok")
                }
            }
        })
        .await;
        assert_eq!(result.unwrap(), "ok");
        assert_eq!(calls, 3);
    }

    #[tokio::test]
    async fn retry_anisette_exhausted_lists_alternatives() {
        let mut calls = 0usize;
        let backoffs = [Duration::from_millis(1), Duration::from_millis(1)];
        let err = retry_anisette_with_backoff("https://ani.iloader.app", &backoffs, || {
            calls += 1;
            async { Err::<(), String>(crate::errors::ANISETTE_UNAVAILABLE.to_string()) }
        })
        .await
        .unwrap_err();
        assert_eq!(calls, 3);
        assert!(
            err.starts_with(crate::errors::ANISETTE_UNAVAILABLE),
            "{err}"
        );
        assert!(!err.contains("https://ani.iloader.app"), "{err}");
        assert!(err.contains("https://mac-ani.jkcoxson.com"), "{err}");
        assert!(err.contains("muxdrome connect"), "{err}");
    }

    #[tokio::test]
    async fn retry_anisette_does_not_retry_other_errors() {
        let mut calls = 0usize;
        let backoffs = [Duration::from_millis(1), Duration::from_millis(1)];
        let err = retry_anisette_with_backoff("https://ani.iloader.app", &backoffs, || {
            calls += 1;
            async { Err::<(), String>(crate::errors::PASSWORD_REJECTED.to_string()) }
        })
        .await
        .unwrap_err();
        assert_eq!(calls, 1);
        assert_eq!(err, crate::errors::PASSWORD_REJECTED);
    }
}
