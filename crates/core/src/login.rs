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
use crate::vault::{VaultStorage, KEYCHAIN_SERVICE};

const MISSING_ANISETTE_URL: &str =
    "anisette_url is not set in config.toml; Apple ID account connect refused before contacting Apple";
const ANISETTE_PROBE_TIMEOUT: Duration = Duration::from_secs(8);

/// Suggested remote-v3 servers (same order as config.example.toml).
/// Not used automatically; connect always asks the user to keep, pick, or type.
const SUGGESTED_ANISETTE_URLS: &[&str] = &[
    "https://mac-ani.jkcoxson.com",
    "https://ani.iloader.app",
    "https://ani3.stikstore.app",
    "https://new.ani.sidestore.io",
];

pub async fn run(io: Arc<dyn Interact>) -> Result<()> {
    let (path, config) = config::load()?;
    log::info!("config path {}", path.display());

    let email = resolve_apple_id(&path, &config, io.as_ref())?;
    log::info!("using apple_id {email}");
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
    log::info!("anisette_provider {anisette_provider}");
    let anisette_url = resolve_anisette_url_for_login(
        path,
        config.anisette_url.clone(),
        used_keychain_password,
        io.as_ref(),
    )
    .await?;
    log::info!("using anisette_url {anisette_url}");

    let mut password = crate::credentials::resolve_password(email, io.as_ref())?;

    let mut account = loop {
        match attempt_login(email, &anisette_url, &password, io.clone()).await {
            Ok(account) => break account,
            Err(err) if looks_like_password_rejection(&err) => {
                log::error!("{err}");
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
        log::info!("saved password to keychain service {KEYCHAIN_SERVICE}");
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

    if accounts.is_empty() && current.is_none() {
        let entered = io.ask("Apple ID email: ")?;
        if entered.is_empty() {
            bail!("Apple ID email is empty");
        }
        config::set_current_account(path, &entered)?;
        log::info!("updated accounts in {}", path.display());
        return Ok(entered);
    }

    io.say("Choose Apple ID:");
    if current.is_some() {
        io.say("  Enter  keep current");
    }
    for (index, email) in accounts.iter().enumerate() {
        let mark = if current.as_deref() == Some(email.as_str()) {
            " (current)"
        } else {
            ""
        };
        io.say(&format!("  {}  {email}{mark}", index + 1));
    }
    io.say("  Or type a new email");

    let entered = io.ask("> ")?;
    let chosen = match entered.as_str() {
        "" => match current.as_deref() {
            Some(email) => email.to_string(),
            None => bail!("Apple ID email is empty"),
        },
        other => {
            if let Ok(index) = other.parse::<usize>() {
                if (1..=accounts.len()).contains(&index) {
                    accounts[index - 1].clone()
                } else {
                    other.trim().to_string()
                }
            } else {
                other.trim().to_string()
            }
        }
    };
    if chosen.is_empty() {
        bail!("Apple ID email is empty");
    }

    if current.as_deref() != Some(chosen.as_str()) || !accounts.iter().any(|item| item == &chosen) {
        config::set_current_account(path, &chosen)?;
        log::info!("updated accounts in {}", path.display());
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
        io.say("Choose Apple ID:");
        if current.is_some() {
            io.say("  Enter  keep current");
        }
        for (index, email) in accounts.iter().enumerate() {
            let mark = if current == Some(email.as_str()) {
                " (current)"
            } else {
                ""
            };
            io.say(&format!("  {}  {email}{mark}", index + 1));
        }

        let entered = io.ask("> ")?;
        match parse_existing_account_choice(&entered, current, &accounts) {
            Some(email) => email,
            None if entered.is_empty() => bail!("no current apple_id; pick a listed number"),
            None => {
                bail!("unknown account; pick a listed number (new emails need muxdrome connect)")
            }
        }
    };

    if current != Some(chosen.as_str()) {
        config::set_current_account(path, &chosen)?;
        log::info!("updated apple_id to {chosen} in {}", path.display());
    }
    Ok(chosen)
}

fn log_account_list(current: Option<&str>, accounts: &[String]) {
    match current {
        Some(email) => log::info!("apple_id {email}"),
        None => log::info!("apple_id not set"),
    }
    if accounts.is_empty() {
        log::info!("accounts (none)");
    } else {
        log::info!("accounts {}", accounts.join(", "));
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

/// Parse chooser input: empty → current; `1..n` → list entry; otherwise exact email match.
fn parse_existing_account_choice(
    input: &str,
    current: Option<&str>,
    accounts: &[String],
) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return current.map(str::to_string);
    }
    if let Ok(index) = trimmed.parse::<usize>() {
        if (1..=accounts.len()).contains(&index) {
            return Some(accounts[index - 1].clone());
        }
        return None;
    }
    if accounts.iter().any(|item| item == trimmed) || current == Some(trimmed) {
        return Some(trimmed.to_string());
    }
    None
}

async fn resolve_anisette_url_for_login(
    path: &std::path::Path,
    configured: Option<String>,
    skip_menu_if_configured: bool,
    io: &dyn Interact,
) -> Result<String> {
    match configured.as_deref() {
        Some(current) => log::info!("anisette_url {current}"),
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
                    log::info!("updated anisette_url in {}", path.display());
                    log::info!(
                        "switching anisette servers usually needs a fresh device identity; run muxdrome quit if connect fails"
                    );
                }
                return Ok(chosen);
            }
            Err(err) => {
                log::error!("{err}");
                io.say("Choose another anisette_url.");
            }
        }
    }
}

fn prompt_anisette_url_choice(configured: Option<&str>, io: &dyn Interact) -> Result<String> {
    io.say("Choose anisette_url:");
    if configured.is_some() {
        io.say("  Enter  keep current");
    }
    for (index, url) in SUGGESTED_ANISETTE_URLS.iter().enumerate() {
        let mark = if configured == Some(*url) {
            " (current)"
        } else {
            ""
        };
        io.say(&format!("  {}  {url}{mark}", index + 1));
    }
    io.say("  Or type a full https:// URL");

    let entered = io.ask("> ")?;
    match entered.as_str() {
        "" => match configured {
            Some(current) => Ok(current.to_string()),
            None => {
                log::error!("{MISSING_ANISETTE_URL}");
                bail!("{MISSING_ANISETTE_URL}");
            }
        },
        other => {
            if let Ok(index) = other.parse::<usize>() {
                if (1..=SUGGESTED_ANISETTE_URLS.len()).contains(&index) {
                    return Ok(SUGGESTED_ANISETTE_URLS[index - 1].to_string());
                }
            }
            normalize_anisette_url(other)
        }
    }
}

fn normalize_anisette_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("anisette_url is empty");
    }
    let url = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        bail!("anisette_url must be an http(s) URL");
    }
    // Strip a trailing slash so config stays stable across re-entry.
    Ok(url.trim_end_matches('/').to_string())
}

fn anisette_client_info_url(base: &str) -> String {
    format!("{}/v3/client_info", base.trim_end_matches('/'))
}

/// Live check: GET /v3/client_info must return HTTP 2xx JSON with client_info.
async fn probe_anisette_url(base: &str) -> Result<()> {
    let probe = anisette_client_info_url(base);
    log::info!("checking anisette_url {probe}");

    let client = reqwest::Client::builder()
        .timeout(ANISETTE_PROBE_TIMEOUT)
        .build()
        .map_err(|err| anyhow!("failed to build HTTP client: {err}"))?;

    let response = client
        .get(&probe)
        .send()
        .await
        .map_err(|err| anyhow!("anisette_url is unreachable ({probe}): {err}"))?;
    let status = response.status();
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

fn log_team(team: &DeveloperTeam) {
    let name = team.name.as_deref().unwrap_or("unnamed");
    log::info!("team {name} id {}", team.team_id);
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

fn two_factor_wait_message(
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
    fn existing_account_choice_parses_enter_index_and_email() {
        let accounts = vec!["a@ex.com".into(), "b@ex.com".into()];
        assert_eq!(
            parse_existing_account_choice("", Some("a@ex.com"), &accounts).as_deref(),
            Some("a@ex.com")
        );
        assert_eq!(
            parse_existing_account_choice("2", Some("a@ex.com"), &accounts).as_deref(),
            Some("b@ex.com")
        );
        assert_eq!(
            parse_existing_account_choice("b@ex.com", Some("a@ex.com"), &accounts).as_deref(),
            Some("b@ex.com")
        );
        assert_eq!(
            parse_existing_account_choice("9", Some("a@ex.com"), &accounts),
            None
        );
        assert_eq!(
            parse_existing_account_choice("new@ex.com", Some("a@ex.com"), &accounts),
            None
        );
    }
}
