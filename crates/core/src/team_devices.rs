//! List devices registered on the Apple developer team (Apple portal).
//!
//! Unlike `muxdrome devices` (which queries local usbmuxd for currently connected
//! USB / Wi-Fi devices), this command queries Apple's portal for all devices
//! registered under the selected Apple ID's team, whether connected or not.

use std::sync::Arc;

use anyhow::{anyhow, bail, Result};
use isideload::anisette::remote_v3::ANISETTE_STATE_KEY;
use isideload::dev::developer_session::DeveloperSession;
use isideload::dev::devices::DevicesApi;
use isideload::dev::teams::TeamsApi;
use unicode_width::UnicodeWidthStr;

use crate::config;
use crate::credentials;
use crate::errors;
use crate::interact::Interact;
use crate::login;
use crate::style::green;
use crate::vault::VaultStorage;

pub async fn run(io: Arc<dyn Interact>) -> Result<()> {
    let (path, cfg) = config::load()?;
    log::info!("config path {}", green(path.display()));

    let email = login::choose_existing_account(&path, &cfg, io.as_ref())?;
    log::info!("using apple_id {}", green(&email));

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
        .map_err(map_team_devices_error)?;
    let teams = session.list_teams().await.map_err(map_team_devices_error)?;
    let team = teams
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("no developer teams available for {email}"))?;
    let team_name = team.name.as_deref().unwrap_or("unnamed").to_string();
    let team_id = team.team_id.clone();

    let devices = session
        .list_devices(&team, None)
        .await
        .map_err(map_team_devices_error)?;

    if devices.is_empty() {
        log::info!(
            "{}",
            green(format!(
                "no registered devices for team {team_name} ({team_id})"
            ))
        );
        return Ok(());
    }

    let rows: Vec<Vec<String>> = devices
        .iter()
        .enumerate()
        .map(|(index, device)| {
            vec![
                (index + 1).to_string(),
                team_name.clone(),
                team_id.clone(),
                device.name.as_deref().unwrap_or("-").to_string(),
                device.device_number.clone(),
                device.device_id.as_deref().unwrap_or("-").to_string(),
                device.status.as_deref().unwrap_or("-").to_string(),
            ]
        })
        .collect();
    let table = render_team_devices_table(&rows);
    log::info!(
        "{} registered device(s) for team {team_name} ({team_id}):\n{table}",
        devices.len()
    );
    Ok(())
}

const TEAM_DEVICES_HEADERS: [&str; 7] = [
    "#",
    "team",
    "team_id",
    "name",
    "udid",
    "device_id",
    "status",
];

fn render_team_devices_table(rows: &[Vec<String>]) -> String {
    const RESET: &str = "\x1b[0m";
    const BOLD: &str = "\x1b[1m";
    const DIM: &str = "\x1b[2m";
    const CYAN: &str = "\x1b[36m";

    let cols = TEAM_DEVICES_HEADERS.len();
    let mut widths = vec![0usize; cols];
    for (i, header) in TEAM_DEVICES_HEADERS.iter().enumerate() {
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
    for (i, header) in TEAM_DEVICES_HEADERS.iter().enumerate() {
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
            out.push(' ');
            out.push_str(&pad_cell(cell, widths[i]));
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
    UnicodeWidthStr::width(text)
}

fn map_team_devices_error(err: impl std::fmt::Display) -> anyhow::Error {
    crate::errors::map_classified(err, classify_team_devices_error, "team-devices detail")
}

fn classify_team_devices_error(text: &str) -> String {
    crate::errors::classify_certs_like(text)
        .unwrap_or_else(|| "failed to list team devices".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn team_devices_table_renders_headers_and_rows() {
        let rows = [vec![
            "1".into(),
            "张 春晖".into(),
            "Y2N8B86PXV".into(),
            "muxdrome-device".into(),
            "00008150-000969E03C47401C".into(),
            "DEV123".into(),
            "c".into(),
        ]];
        let table = render_team_devices_table(&rows);
        for col in TEAM_DEVICES_HEADERS {
            assert!(table.contains(col), "{table}");
        }
        assert!(table.contains("00008150-000969E03C47401C"), "{table}");
        assert!(table.contains("DEV123"), "{table}");
    }
}
