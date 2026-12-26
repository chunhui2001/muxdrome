//! Apple ID connect with injectable 2FA. Does not sign or install.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use isideload::anisette::remote_v3::{
    anisette_state_key, RemoteV3AnisetteProvider, ANISETTE_STATE_KEY,
};
use isideload::auth::apple_account::AppleAccount;
use isideload::dev::developer_session::DeveloperSession;
use isideload::dev::teams::{DeveloperTeam, TeamsApi};
use isideload::util::storage::SideloadingStorage;

use crate::config;
use crate::interact::Interact;
use crate::style::green;
use crate::vault::{VaultStorage, KEYCHAIN_SERVICE};

const ANISETTE_PROBE_TIMEOUT: Duration = Duration::from_secs(8);

/// Backoff delays when `attempt_login` fails with `ANISETTE_UNAVAILABLE`
/// or `GSA_UNAVAILABLE`. Total attempts = 1 + len (3: immediate, +2s, +4s).
const ANISETTE_RETRY_BACKOFFS: &[Duration] = &[Duration::from_secs(2), Duration::from_secs(4)];

/// New Anisette identities to try after Apple GSA -29004 on one URL, then hop.
const IDENTITY_RETRY_ATTEMPTS: usize = 2;

/// Suggested remote-v3 servers (same order as config.example.toml).
/// Always tried as fallbacks; connect can add extra URLs in front of this list.
const SUGGESTED_ANISETTE_URLS: &[&str] = &[
    "https://ani.iloader.app",
    "https://ani2.iloader.app",
    "https://new.ani.sidestore.io",
    "https://ani3.stikstore.app",
    "https://mac-ani.jkcoxson.com",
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
        match attempt_login(email, &anisette_url, &password, io.clone(), Some(path)).await {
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
    config_path: Option<&Path>,
) -> Result<AppleAccount, String> {
    let extras = extras_from_config(config_path);
    let urls = anisette_url_failover_list(anisette_url, &extras);
    let mut tried = Vec::new();
    let saw_identity_mismatch = Arc::new(AtomicBool::new(false));
    let two_factor_started = Arc::new(AtomicBool::new(false));
    let total = urls.len();
    for (index, url) in urls.iter().enumerate() {
        log::info!(
            "trying anisette_url {} ({}/{})",
            green(url),
            index + 1,
            total
        );
        if let Err(err) = probe_anisette_url(url).await {
            log::warn!("anisette_url {url} failed: {err}");
            tried.push(url.clone());
            continue;
        }
        match retry_anisette_with_backoff(url, ANISETTE_RETRY_BACKOFFS, &two_factor_started, || {
            let saw_identity_mismatch = saw_identity_mismatch.clone();
            retry_identity_mismatch(
                url,
                IDENTITY_RETRY_ATTEMPTS,
                move || {
                    saw_identity_mismatch.store(true, Ordering::SeqCst);
                    reset_ani_state(url);
                },
                &two_factor_started,
                || attempt_login_once(email, url, password, io.clone(), two_factor_started.clone()),
            )
        })
        .await
        {
            Ok(account) => {
                if let Some(path) = config_path {
                    persist_winning_url(path, anisette_url, url);
                }
                return Ok(account);
            }
            Err(err) => {
                let mut saw = saw_identity_mismatch.load(Ordering::SeqCst);
                if hop_after_login_error(&err, &mut saw, two_factor_started.load(Ordering::SeqCst))
                {
                    saw_identity_mismatch.store(saw, Ordering::SeqCst);
                    log::warn!("anisette_url {url} failed: {err}");
                    tried.push(url.clone());
                } else {
                    return Err(err);
                }
            }
        }
    }
    Err(failover_exhausted(&tried))
}

/// Vault keys to prefetch: this URL's identity, plus the legacy shared key.
pub(crate) fn anisette_vault_warmup_keys(url: &str) -> Vec<String> {
    let keyed = anisette_state_key(url);
    if keyed == ANISETTE_STATE_KEY {
        vec![keyed]
    } else {
        vec![keyed, ANISETTE_STATE_KEY.to_string()]
    }
}

pub(crate) fn warmup_account_vault(email: &str, anisette_url: &str) -> anyhow::Result<()> {
    let password_key = crate::credentials::password_key(email);
    let cert_key = crate::credentials::cert_key(email);
    let ani_keys = anisette_vault_warmup_keys(anisette_url);
    let mut keys = vec![password_key, cert_key];
    keys.extend(ani_keys);
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    VaultStorage::muxdrome().warmup(&refs)
}

fn extras_from_config(path: Option<&Path>) -> Vec<String> {
    let Some(path) = path else {
        return Vec::new();
    };
    config::load_from(path)
        .map(|cfg| cfg.anisette_urls)
        .unwrap_or_default()
}

fn push_unique_url(out: &mut Vec<String>, url: &str) {
    let url = url.trim().trim_end_matches('/');
    if url.is_empty() {
        return;
    }
    if out.iter().any(|item| item.eq_ignore_ascii_case(url)) {
        return;
    }
    out.push(url.to_string());
}

/// Last winner, then extras, then the built-in suggested servers (no duplicates).
pub fn anisette_url_failover_list(current_url: &str, extras: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    push_unique_url(&mut out, current_url);
    for extra in extras {
        push_unique_url(&mut out, extra);
    }
    for url in SUGGESTED_ANISETTE_URLS {
        push_unique_url(&mut out, url);
    }
    out
}

#[cfg(test)]
async fn walk_anisette_urls<T, F, Fut>(urls: &[String], mut op: F) -> Result<(T, String), String>
where
    F: FnMut(&str, usize) -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let mut tried = Vec::new();
    let mut saw_identity_mismatch = false;
    let total = urls.len();
    for (index, url) in urls.iter().enumerate() {
        log::info!(
            "trying anisette_url {} ({}/{})",
            green(url),
            index + 1,
            total
        );
        match op(url, IDENTITY_RETRY_ATTEMPTS).await {
            Ok(value) => return Ok((value, url.clone())),
            Err(err) if hop_after_login_error(&err, &mut saw_identity_mismatch, false) => {
                log::warn!("anisette_url {url} failed: {err}");
                tried.push(url.clone());
            }
            Err(err) => return Err(err),
        }
    }
    Err(failover_exhausted(&tried))
}

#[cfg(test)]
async fn walk_anisette_urls_with_probe<T, P, F, PFut, Fut>(
    urls: &[String],
    mut probe: P,
    mut op: F,
) -> Result<(T, String), String>
where
    P: FnMut(&str) -> PFut,
    PFut: std::future::Future<Output = Result<(), String>>,
    F: FnMut(&str, usize) -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let mut tried = Vec::new();
    let mut saw_identity_mismatch = false;
    let total = urls.len();
    for (index, url) in urls.iter().enumerate() {
        log::info!(
            "trying anisette_url {} ({}/{})",
            green(url),
            index + 1,
            total
        );
        if let Err(err) = probe(url).await {
            log::warn!("anisette_url {url} failed: {err}");
            tried.push(url.clone());
            continue;
        }
        match op(url, IDENTITY_RETRY_ATTEMPTS).await {
            Ok(value) => return Ok((value, url.clone())),
            Err(err) if hop_after_login_error(&err, &mut saw_identity_mismatch, false) => {
                log::warn!("anisette_url {url} failed: {err}");
                tried.push(url.clone());
            }
            Err(err) => return Err(err),
        }
    }
    Err(failover_exhausted(&tried))
}

fn persist_winning_url(path: &Path, started: &str, winner: &str) {
    let start = started.trim().trim_end_matches('/');
    let win = winner.trim().trim_end_matches('/');
    if start.eq_ignore_ascii_case(win) {
        return;
    }
    match config::set_anisette_url(path, winner) {
        Ok(()) => log::info!(
            "updated anisette_url to {} in {}",
            green(winner),
            green(path.display())
        ),
        Err(err) => log::warn!("login ok but could not save anisette_url: {err}"),
    }
}

/// After Apple already refused the device identity in this walk, a later
/// "incorrect account" is treated as another identity hop, not a password prompt.
/// Once 2FA has started, stay on this Anisette URL: hopping would re-prompt.
fn hop_after_login_error(
    err: &str,
    saw_identity_mismatch: &mut bool,
    two_factor_started: bool,
) -> bool {
    if two_factor_started {
        return false;
    }
    if looks_like_identity_mismatch(err) {
        *saw_identity_mismatch = true;
        return true;
    }
    if err == crate::errors::ANISETTE_UNAVAILABLE || err == crate::errors::GSA_UNAVAILABLE {
        return true;
    }
    if *saw_identity_mismatch && looks_like_password_rejection(err) {
        log::warn!(
            "Apple returned a generic account error after identity rejects; \
trying next Anisette server"
        );
        return true;
    }
    false
}

fn failover_exhausted(tried: &[String]) -> String {
    let mut out = String::from("Could not connect using any Anisette server:");
    for url in tried {
        out.push_str("\n  - ");
        out.push_str(url);
    }
    out
}

async fn attempt_login_once(
    email: &str,
    anisette_url: &str,
    password: &str,
    io: Arc<dyn Interact>,
    two_factor_started: Arc<AtomicBool>,
) -> Result<AppleAccount, String> {
    let provider = RemoteV3AnisetteProvider::new(
        anisette_url,
        Box::new(VaultStorage::muxdrome()),
        "0".to_string(),
    )
    .map_err(|err| classify_login_error_from_detail(&err.to_string()))?
    .set_client_info_override(None);

    AppleAccount::builder(email)
        .anisette_provider(provider)
        .login(password, move |params| {
            two_factor_started.store(true, Ordering::SeqCst);
            let io = io.clone();
            async move { io.two_factor(params) }
        })
        .await
        .map_err(|err| classify_login_error_from_detail(&err.to_string()))
}

fn reset_ani_state(url: &str) {
    let key = anisette_state_key(url);
    match VaultStorage::muxdrome().delete(&key) {
        Ok(true) => log::info!("cleared Anisette identity {key} from keychain"),
        Ok(false) => log::debug!("no stored Anisette identity {key} to clear"),
        Err(err) => log::warn!("could not clear Anisette identity {key}: {err}"),
    }
}

async fn retry_identity_mismatch<T, F, Fut>(
    _anisette_url: &str,
    attempts: usize,
    mut reset: impl FnMut(),
    two_factor_started: &AtomicBool,
    mut op: F,
) -> Result<T, String>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let mut attempt = 1;
    loop {
        match op().await {
            Ok(value) => return Ok(value),
            Err(err) if looks_like_identity_mismatch(&err) => {
                if two_factor_started.load(Ordering::SeqCst) || attempt >= attempts {
                    return Err(err);
                }
                log::warn!(
                    "Apple rejected device identity (attempt {attempt}/{attempts}); \
trying a new Anisette identity"
                );
                reset();
                attempt += 1;
            }
            Err(err) => return Err(err),
        }
    }
}

async fn retry_anisette_with_backoff<T, F, Fut>(
    anisette_url: &str,
    backoffs: &[Duration],
    two_factor_started: &AtomicBool,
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
            Err(err)
                if retryable_unavailable(&err) && !two_factor_started.load(Ordering::SeqCst) =>
            {
                if let Some(&delay) = backoffs.get(attempt - 1) {
                    if err == crate::errors::GSA_UNAVAILABLE {
                        log::warn!(
                            "Apple login temporarily unavailable (attempt {attempt}/{total}); \
retrying in {}s",
                            delay.as_secs()
                        );
                    } else {
                        log::warn!(
                            "Anisette unavailable at {anisette_url} (attempt {attempt}/{total}); \
retrying in {}s",
                            delay.as_secs()
                        );
                    }
                    tokio::time::sleep(delay).await;
                    attempt += 1;
                    continue;
                }
                return Err(err);
            }
            Err(err) => return Err(err),
        }
    }
}

/// Suggested Anisette URLs excluding `current_url` (case-insensitive, ignoring trailing `/`).
#[cfg(test)]
fn alternative_anisette_urls(current_url: &str) -> Vec<&'static str> {
    let current = current_url.trim().trim_end_matches('/');
    SUGGESTED_ANISETTE_URLS
        .iter()
        .copied()
        .filter(|url| !url.trim_end_matches('/').eq_ignore_ascii_case(current))
        .collect()
}

pub fn looks_like_password_rejection(message: &str) -> bool {
    crate::errors::looks_like_password_rejection(message)
}

pub fn looks_like_identity_mismatch(message: &str) -> bool {
    crate::errors::looks_like_identity_mismatch(message)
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

    // Consecutive login with a keychain password and a stored URL: skip the
    // extras page. Failover walks extras and suggested if this URL is refused.
    if skip_menu_if_configured {
        if let Some(current) = configured.as_deref() {
            log::info!("keeping anisette_url (keychain password present)");
            return Ok(current.to_string());
        }
    }

    resolve_anisette_url(path, configured, io).await
}

async fn resolve_anisette_url(
    path: &std::path::Path,
    configured: Option<String>,
    io: &dyn Interact,
) -> Result<String> {
    let existing = extras_from_config(Some(path));
    let mut extras_seed = existing.clone();
    loop {
        let submitted =
            io.choose_anisette_url(configured.as_deref(), SUGGESTED_ANISETTE_URLS, &extras_seed)?;
        let extras = match crate::interact::parse_anisette_extras(&submitted) {
            Ok(extras) => custom_extras(extras),
            Err(err) => {
                io.report_error(&err.to_string());
                continue;
            }
        };
        let mut failed = false;
        for url in &extras {
            if let Err(err) = probe_anisette_url(url).await {
                log::error!("{err}");
                io.report_error(&err.to_string());
                failed = true;
            }
        }
        if failed {
            extras_seed = extras;
            io.say("Add another Anisette URL, or continue without extras.");
            continue;
        }
        persist_extras(path, &extras, !existing.is_empty());
        return Ok(configured.unwrap_or_default());
    }
}

fn custom_extras(urls: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for url in urls {
        if SUGGESTED_ANISETTE_URLS.iter().any(|item| {
            item.trim_end_matches('/')
                .eq_ignore_ascii_case(url.trim_end_matches('/'))
        }) {
            continue;
        }
        push_unique_url(&mut out, &url);
    }
    out
}

fn persist_extras(path: &Path, extras: &[String], had_extras: bool) {
    if extras.is_empty() && !had_extras {
        return;
    }
    match config::set_anisette_urls(path, extras) {
        Ok(()) => {
            if extras.is_empty() {
                log::info!("cleared extra anisette_urls in {}", green(path.display()));
            } else {
                log::info!("updated anisette_urls in {}", green(path.display()));
            }
        }
        Err(err) => log::warn!("could not save anisette_urls: {err}"),
    }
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
    let message = classify_login_error_from_detail(&err.to_string());
    log::error!("{message}");
    anyhow!(message)
}

fn classify_login_error_from_detail(detail: &str) -> String {
    let message = classify_login_error(detail);
    if looks_like_identity_mismatch(&message)
        || looks_like_password_rejection(&message)
        || message == crate::errors::GSA_UNAVAILABLE
    {
        log::warn!("connect detail: {detail}");
    } else {
        log::debug!("connect detail: {detail}");
    }
    message
}

fn retryable_unavailable(err: &str) -> bool {
    err == crate::errors::ANISETTE_UNAVAILABLE || err == crate::errors::GSA_UNAVAILABLE
}

fn classify_login_error(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if looks_like_identity_mismatch(text) {
        return crate::errors::IDENTITY_MISMATCH.to_string();
    }
    if crate::errors::looks_like_gsa_unavailable(text) {
        return crate::errors::GSA_UNAVAILABLE.to_string();
    }
    if looks_like_anisette(&lower) {
        return crate::errors::ANISETTE_UNAVAILABLE.to_string();
    }
    if crate::errors::looks_like_verification(&lower) {
        return crate::errors::verification_failed("connect");
    }
    if let Some(apple_message) = auth_error_message(text) {
        return format!("Apple ID password or account rejected: {apple_message}");
    }
    // Unclassified GSA / parse failures: keep rotating identity and URL.
    crate::errors::IDENTITY_MISMATCH.to_string()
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
    fn environment_mismatch_is_not_a_password_problem() {
        let report = "\
GrandSlam error during initial login request
 ● Auth error -29004: This action could not be completed due to possible environment mismatch.
";
        let message = classify_login_error(report);
        assert_eq!(message, crate::errors::IDENTITY_MISMATCH);
        assert!(!looks_like_password_rejection(&message));
        assert!(looks_like_identity_mismatch(&message));
        assert!(!looks_like_password_rejection(
            "Apple ID password or account rejected: This action could not be completed due to possible environment mismatch."
        ));
    }

    #[test]
    fn gsa_http_503_is_temporarily_unavailable_not_identity() {
        let report = "\
Failed to log in to Apple ID
 ● Failed to send initial login request
 ● Received error response from grandslam
 ● HTTP status server error (503 Service Temporarily Unavailable) for url (https://gsa.apple.com/grandslam/GsService2)
";
        let message = classify_login_error(report);
        assert_eq!(message, crate::errors::GSA_UNAVAILABLE);
        assert!(!looks_like_identity_mismatch(&message));
        assert!(!looks_like_password_rejection(&message));
        assert!(!looks_like_identity_mismatch(report));
    }

    #[test]
    fn failed_to_login_again_503_is_gsa_unavailable() {
        let report = "\
Failed to login again
 ● Failed to send initial login request
 ● Received error response from grandslam
 ● HTTP status server error (503 Service Temporarily Unavailable) for url (https://gsa.apple.com/grandslam/GsService2)
";
        assert_eq!(classify_login_error(report), crate::errors::GSA_UNAVAILABLE);
    }

    #[test]
    fn suggested_urls_include_ani2() {
        assert!(SUGGESTED_ANISETTE_URLS.contains(&"https://ani2.iloader.app"));
        assert_eq!(SUGGESTED_ANISETTE_URLS[1], "https://ani2.iloader.app");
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
    fn unclassified_grandslam_failures_are_identity_problems() {
        let missing = classify_login_error("grandslam response missing 'Response'");
        assert_eq!(missing, crate::errors::IDENTITY_MISMATCH);
        assert!(!looks_like_password_rejection(&missing));
        let parse = classify_login_error("Failed to parse initial login response");
        assert_eq!(parse, crate::errors::IDENTITY_MISMATCH);
        assert!(!looks_like_password_rejection(&parse));
        let proof = classify_login_error("Negotiation failed, server proof mismatch: bad mac");
        assert_eq!(proof, crate::errors::IDENTITY_MISMATCH);
    }

    #[test]
    fn verification_failures_are_not_identity_retries() {
        let message = classify_login_error("verification code incorrect");
        assert!(message.contains("verification"), "{message}");
        assert!(!looks_like_identity_mismatch(&message));
        assert!(!looks_like_password_rejection(&message));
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

    #[test]
    fn failover_list_puts_current_first_without_dupes() {
        let list = anisette_url_failover_list("https://ani.iloader.app/", &[]);
        assert_eq!(list[0], "https://ani.iloader.app");
        assert_eq!(list.len(), SUGGESTED_ANISETTE_URLS.len());
        let custom = anisette_url_failover_list("https://ani.example.test", &[]);
        assert_eq!(custom[0], "https://ani.example.test");
        assert_eq!(custom.len(), SUGGESTED_ANISETTE_URLS.len() + 1);
        assert!(custom[1..]
            .iter()
            .eq(SUGGESTED_ANISETTE_URLS.iter().copied()));
    }

    #[test]
    fn failover_list_puts_extras_before_suggested() {
        let extras = vec!["https://ani.example.test".into()];
        let list = anisette_url_failover_list("", &extras);
        assert_eq!(list[0], "https://ani.example.test");
        assert_eq!(list[1], SUGGESTED_ANISETTE_URLS[0]);
        assert_eq!(list.len(), SUGGESTED_ANISETTE_URLS.len() + 1);
        let with_winner = anisette_url_failover_list("https://ani.iloader.app", &extras);
        assert_eq!(with_winner[0], "https://ani.iloader.app");
        assert_eq!(with_winner[1], "https://ani.example.test");
        let duped = anisette_url_failover_list("", &["https://ani.iloader.app".into()]);
        assert_eq!(duped[0], "https://ani.iloader.app");
        assert_eq!(duped.len(), SUGGESTED_ANISETTE_URLS.len());
    }

    #[test]
    fn persist_extras_skips_empty_when_none() {
        let root = std::env::temp_dir().join(format!(
            "muxdrome-persist-extras-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let path = crate::config::config_path(&root);
        persist_extras(&path, &[], false);
        assert!(!path.exists());
        persist_extras(&path, &["https://ani.example.test".into()], false);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("anisette_urls"));
        assert!(text.contains("https://ani.example.test"));
        assert!(!text.contains("anisette_url ="));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn persist_winning_url_writes_failover_and_skips_same() {
        let root = std::env::temp_dir().join(format!(
            "muxdrome-persist-ani-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let path = crate::config::config_path(&root);
        persist_winning_url(&path, "https://ani.iloader.app/", "https://ani.iloader.app");
        assert!(!path.exists());
        persist_winning_url(
            &path,
            "https://ani.iloader.app",
            "https://new.ani.sidestore.io",
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("anisette_url = \"https://new.ani.sidestore.io\""));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn retry_anisette_succeeds_after_transient_failure() {
        let mut calls = 0usize;
        let backoffs = [Duration::from_millis(1), Duration::from_millis(1)];
        let result = retry_anisette_with_backoff(
            "https://ani.iloader.app",
            &backoffs,
            &AtomicBool::new(false),
            || {
                calls += 1;
                let current = calls;
                async move {
                    if current < 3 {
                        Err(crate::errors::ANISETTE_UNAVAILABLE.to_string())
                    } else {
                        Ok("ok")
                    }
                }
            },
        )
        .await;
        assert_eq!(result.unwrap(), "ok");
        assert_eq!(calls, 3);
    }

    #[tokio::test]
    async fn retry_anisette_exhausted_lists_alternatives() {
        let mut calls = 0usize;
        let backoffs = [Duration::from_millis(1), Duration::from_millis(1)];
        let err = retry_anisette_with_backoff(
            "https://ani.iloader.app",
            &backoffs,
            &AtomicBool::new(false),
            || {
                calls += 1;
                async { Err::<(), String>(crate::errors::ANISETTE_UNAVAILABLE.to_string()) }
            },
        )
        .await
        .unwrap_err();
        assert_eq!(calls, 3);
        assert_eq!(err, crate::errors::ANISETTE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn retry_identity_resets_then_succeeds() {
        let mut calls = 0usize;
        let mut resets = 0usize;
        let result = retry_identity_mismatch(
            "https://ani.iloader.app",
            6,
            || resets += 1,
            &AtomicBool::new(false),
            || {
                calls += 1;
                let current = calls;
                async move {
                    if current < 3 {
                        Err(crate::errors::IDENTITY_MISMATCH.to_string())
                    } else {
                        Ok("ok")
                    }
                }
            },
        )
        .await;
        assert_eq!(result.unwrap(), "ok");
        assert_eq!(calls, 3);
        assert_eq!(resets, 2);
    }

    #[tokio::test]
    async fn retry_identity_exhausted_lists_alternatives() {
        let mut calls = 0usize;
        let err = retry_identity_mismatch(
            "https://ani.iloader.app",
            3,
            || {},
            &AtomicBool::new(false),
            || {
                calls += 1;
                async { Err::<(), String>(crate::errors::IDENTITY_MISMATCH.to_string()) }
            },
        )
        .await
        .unwrap_err();
        assert_eq!(calls, 3);
        assert_eq!(err, crate::errors::IDENTITY_MISMATCH);
        assert!(!looks_like_password_rejection(&err), "{err}");
    }

    #[tokio::test]
    async fn walk_urls_fails_over_after_identity_exhaustion() {
        let urls = vec![
            "https://ani.iloader.app".into(),
            "https://new.ani.sidestore.io".into(),
        ];
        let mut seen = Vec::new();
        let result = walk_anisette_urls(&urls, |url, attempts| {
            seen.push((url.to_string(), attempts));
            let url = url.to_string();
            async move {
                if url.contains("iloader") {
                    Err(crate::errors::IDENTITY_MISMATCH.to_string())
                } else {
                    Ok("ok")
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(result.0, "ok");
        assert_eq!(result.1, "https://new.ani.sidestore.io");
        assert_eq!(
            seen,
            vec![
                ("https://ani.iloader.app".into(), IDENTITY_RETRY_ATTEMPTS),
                (
                    "https://new.ani.sidestore.io".into(),
                    IDENTITY_RETRY_ATTEMPTS
                ),
            ]
        );
    }

    #[test]
    fn hop_after_login_error_password_only_after_identity() {
        let mut saw = false;
        assert!(!hop_after_login_error(
            crate::errors::PASSWORD_REJECTED,
            &mut saw,
            false
        ));
        assert!(!saw);
        assert!(hop_after_login_error(
            crate::errors::IDENTITY_MISMATCH,
            &mut saw,
            false
        ));
        assert!(saw);
        assert!(hop_after_login_error(
            "Apple ID password or account rejected: Your account information was entered incorrectly",
            &mut saw,
            false
        ));
        assert!(!hop_after_login_error(
            crate::errors::verification_failed("connect").as_str(),
            &mut saw,
            false
        ));
    }

    #[test]
    fn hop_after_login_error_gsa_unavailable_without_identity() {
        let mut saw = false;
        assert!(hop_after_login_error(
            crate::errors::GSA_UNAVAILABLE,
            &mut saw,
            false
        ));
        assert!(!saw);
        assert!(hop_after_login_error(
            crate::errors::ANISETTE_UNAVAILABLE,
            &mut saw,
            false
        ));
        assert!(!saw);
    }

    #[test]
    fn hop_after_login_error_stops_after_two_factor() {
        let mut saw = false;
        assert!(!hop_after_login_error(
            crate::errors::GSA_UNAVAILABLE,
            &mut saw,
            true
        ));
        assert!(!hop_after_login_error(
            crate::errors::IDENTITY_MISMATCH,
            &mut saw,
            true
        ));
        assert!(!saw);
        assert!(!hop_after_login_error(
            "Apple ID password or account rejected: Your account information was entered incorrectly",
            &mut saw,
            true
        ));
    }

    #[tokio::test]
    async fn walk_urls_hops_on_gsa_unavailable() {
        let urls = vec![
            "https://ani.iloader.app".into(),
            "https://new.ani.sidestore.io".into(),
        ];
        let mut seen = Vec::new();
        let result = walk_anisette_urls(&urls, |url, _| {
            seen.push(url.to_string());
            let url = url.to_string();
            async move {
                if url.contains("iloader") {
                    Err(crate::errors::GSA_UNAVAILABLE.to_string())
                } else {
                    Ok("ok")
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(result.0, "ok");
        assert_eq!(result.1, "https://new.ani.sidestore.io");
        assert_eq!(
            seen,
            vec![
                "https://ani.iloader.app".to_string(),
                "https://new.ani.sidestore.io".to_string(),
            ]
        );
    }

    #[tokio::test]
    async fn walk_urls_does_not_failover_on_password_errors() {
        let urls = vec![
            "https://ani.iloader.app".into(),
            "https://new.ani.sidestore.io".into(),
        ];
        let mut calls = 0usize;
        let err = walk_anisette_urls(&urls, |_, _| {
            calls += 1;
            async { Err::<(), String>(crate::errors::PASSWORD_REJECTED.to_string()) }
        })
        .await
        .unwrap_err();
        assert_eq!(calls, 1);
        assert_eq!(err, crate::errors::PASSWORD_REJECTED);
    }

    #[tokio::test]
    async fn walk_urls_hops_on_password_after_identity_mismatch() {
        let urls = vec![
            "https://ani.iloader.app".into(),
            "https://new.ani.sidestore.io".into(),
            "https://ani3.stikstore.app".into(),
        ];
        let mut seen = Vec::new();
        let result = walk_anisette_urls(&urls, |url, _| {
            seen.push(url.to_string());
            let url = url.to_string();
            async move {
                if url.contains("iloader") {
                    Err(crate::errors::IDENTITY_MISMATCH.to_string())
                } else if url.contains("sidestore") {
                    Err(
                        "Apple ID password or account rejected: Your account information was entered incorrectly"
                            .into(),
                    )
                } else {
                    Ok("ok")
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(result.0, "ok");
        assert_eq!(result.1, "https://ani3.stikstore.app");
        assert_eq!(
            seen,
            vec![
                "https://ani.iloader.app".to_string(),
                "https://new.ani.sidestore.io".to_string(),
                "https://ani3.stikstore.app".to_string(),
            ]
        );
    }

    #[tokio::test]
    async fn walk_urls_exhausted_lists_tried_servers() {
        let urls = vec![
            "https://ani.iloader.app".into(),
            "https://new.ani.sidestore.io".into(),
        ];
        let err = walk_anisette_urls(&urls, |_, _| async {
            Err::<(), String>(crate::errors::IDENTITY_MISMATCH.to_string())
        })
        .await
        .unwrap_err();
        assert!(
            err.starts_with("Could not connect using any Anisette server"),
            "{err}"
        );
        assert!(err.contains("https://ani.iloader.app"), "{err}");
        assert!(err.contains("https://new.ani.sidestore.io"), "{err}");
        assert!(!looks_like_password_rejection(&err), "{err}");
    }

    #[tokio::test]
    async fn retry_anisette_does_not_retry_other_errors() {
        let mut calls = 0usize;
        let backoffs = [Duration::from_millis(1), Duration::from_millis(1)];
        let err = retry_anisette_with_backoff(
            "https://ani.iloader.app",
            &backoffs,
            &AtomicBool::new(false),
            || {
                calls += 1;
                async { Err::<(), String>(crate::errors::PASSWORD_REJECTED.to_string()) }
            },
        )
        .await
        .unwrap_err();
        assert_eq!(calls, 1);
        assert_eq!(err, crate::errors::PASSWORD_REJECTED);
    }

    #[tokio::test]
    async fn retry_gsa_unavailable_succeeds_after_backoff() {
        let mut calls = 0usize;
        let backoffs = [Duration::from_millis(1), Duration::from_millis(1)];
        let result = retry_anisette_with_backoff(
            "https://ani.iloader.app",
            &backoffs,
            &AtomicBool::new(false),
            || {
                calls += 1;
                let current = calls;
                async move {
                    if current < 3 {
                        Err(crate::errors::GSA_UNAVAILABLE.to_string())
                    } else {
                        Ok("ok")
                    }
                }
            },
        )
        .await;
        assert_eq!(result.unwrap(), "ok");
        assert_eq!(calls, 3);
    }

    #[tokio::test]
    async fn retry_identity_does_not_reset_on_gsa_unavailable() {
        let mut calls = 0usize;
        let mut resets = 0usize;
        let err = retry_identity_mismatch(
            "https://ani.iloader.app",
            IDENTITY_RETRY_ATTEMPTS,
            || resets += 1,
            &AtomicBool::new(false),
            || {
                calls += 1;
                async { Err::<(), String>(crate::errors::GSA_UNAVAILABLE.to_string()) }
            },
        )
        .await
        .unwrap_err();
        assert_eq!(calls, 1);
        assert_eq!(resets, 0);
        assert_eq!(err, crate::errors::GSA_UNAVAILABLE);
    }

    #[tokio::test]
    async fn identity_reset_marks_saw_so_later_password_hops() {
        let mut saw = false;
        let mut calls = 0usize;
        let err = retry_identity_mismatch(
            "https://ani.iloader.app",
            IDENTITY_RETRY_ATTEMPTS,
            || saw = true,
            &AtomicBool::new(false),
            || {
                calls += 1;
                let current = calls;
                async move {
                    if current == 1 {
                        Err::<(), String>(crate::errors::IDENTITY_MISMATCH.to_string())
                    } else {
                        Err(crate::errors::GSA_UNAVAILABLE.to_string())
                    }
                }
            },
        )
        .await
        .unwrap_err();
        assert_eq!(calls, 2);
        assert_eq!(err, crate::errors::GSA_UNAVAILABLE);
        assert!(saw);
        assert!(hop_after_login_error(&err, &mut saw, false));
        assert!(hop_after_login_error(
            "Apple ID password or account rejected: Your account information was entered incorrectly",
            &mut saw,
            false
        ));
    }

    #[tokio::test]
    async fn retry_identity_does_not_reset_after_two_factor() {
        let mut calls = 0usize;
        let mut resets = 0usize;
        let two_factor = AtomicBool::new(true);
        let err = retry_identity_mismatch(
            "https://ani.iloader.app",
            IDENTITY_RETRY_ATTEMPTS,
            || resets += 1,
            &two_factor,
            || {
                calls += 1;
                async { Err::<(), String>(crate::errors::IDENTITY_MISMATCH.to_string()) }
            },
        )
        .await
        .unwrap_err();
        assert_eq!(calls, 1);
        assert_eq!(resets, 0);
        assert_eq!(err, crate::errors::IDENTITY_MISMATCH);
    }

    #[tokio::test]
    async fn retry_anisette_does_not_restart_after_two_factor() {
        let mut calls = 0usize;
        let backoffs = [Duration::from_millis(1), Duration::from_millis(1)];
        let two_factor = AtomicBool::new(true);
        let err =
            retry_anisette_with_backoff("https://ani.iloader.app", &backoffs, &two_factor, || {
                calls += 1;
                async { Err::<(), String>(crate::errors::GSA_UNAVAILABLE.to_string()) }
            })
            .await
            .unwrap_err();
        assert_eq!(calls, 1);
        assert_eq!(err, crate::errors::GSA_UNAVAILABLE);
    }

    #[test]
    fn anisette_state_key_is_per_url() {
        assert_eq!(
            anisette_state_key("https://ani.iloader.app/"),
            "ani_state:https://ani.iloader.app"
        );
        assert_ne!(
            anisette_state_key("https://ani.iloader.app"),
            anisette_state_key("https://new.ani.sidestore.io")
        );
        let keys = anisette_vault_warmup_keys("https://ani.iloader.app/");
        assert_eq!(keys[0], "ani_state:https://ani.iloader.app");
        assert_eq!(keys[1], ANISETTE_STATE_KEY);
        assert_eq!(anisette_vault_warmup_keys(""), vec![ANISETTE_STATE_KEY]);
    }

    #[tokio::test]
    async fn probe_failure_hops_without_login() {
        let urls = vec![
            "https://down.example".into(),
            "https://new.ani.sidestore.io".into(),
        ];
        let mut logins = Vec::new();
        let result = walk_anisette_urls_with_probe(
            &urls,
            |url| {
                let url = url.to_string();
                async move {
                    if url.contains("down") {
                        Err(crate::errors::ANISETTE_UNAVAILABLE.to_string())
                    } else {
                        Ok(())
                    }
                }
            },
            |url, _| {
                logins.push(url.to_string());
                async { Ok("ok") }
            },
        )
        .await
        .unwrap();
        assert_eq!(result.0, "ok");
        assert_eq!(result.1, "https://new.ani.sidestore.io");
        assert_eq!(logins, vec!["https://new.ani.sidestore.io"]);
    }

    #[tokio::test]
    async fn password_errors_abort_before_probe_failover() {
        let urls = vec![
            "https://ani.iloader.app".into(),
            "https://new.ani.sidestore.io".into(),
        ];
        let mut probes = 0usize;
        let err = walk_anisette_urls_with_probe(
            &urls,
            |_| {
                probes += 1;
                async { Ok(()) }
            },
            |_, _| async { Err::<(), String>(crate::errors::PASSWORD_REJECTED.to_string()) },
        )
        .await
        .unwrap_err();
        assert_eq!(probes, 1);
        assert_eq!(err, crate::errors::PASSWORD_REJECTED);
    }
}
