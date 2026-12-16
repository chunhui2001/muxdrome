//! Local non-secret settings.
//!
//! Root directory is `$MUXDROME_HOME`, or `~/.config/muxdrome/` when that
//! variable is unset. This module only reads `config.toml`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Result};
use serde::Deserialize;

const FILE_NAME: &str = "config.toml";
const FIELDS: &str = "apple_id, anisette, anisette_url";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub apple_id: Option<String>,
    pub anisette: Option<Anisette>,
    pub anisette_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anisette {
    RemoteV3,
}

impl Anisette {
    fn parse(value: &str) -> Result<Self> {
        match value {
            "remote-v3" => Ok(Self::RemoteV3),
            other => Err(field_error(
                "anisette",
                format!("unknown value \"{other}\", expected remote-v3"),
            )),
        }
    }
}

impl std::fmt::Display for Anisette {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RemoteV3 => f.write_str("remote-v3"),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    #[serde(default)]
    apple_id: Option<String>,
    #[serde(default)]
    anisette: Option<String>,
    #[serde(default)]
    anisette_url: Option<String>,
}

pub fn config_root() -> Result<PathBuf> {
    if let Some(value) = std::env::var_os("MUXDROME_HOME") {
        return root_from(Some(value.as_os_str()), None);
    }
    let home = std::env::var_os("HOME");
    root_from(None, home.as_deref())
}

fn root_from(muxdrome_home: Option<&OsStr>, home: Option<&OsStr>) -> Result<PathBuf> {
    match muxdrome_home {
        Some(value) if !value.is_empty() => Ok(PathBuf::from(value)),
        Some(_) => bail!("MUXDROME_HOME is empty"),
        None => {
            let Some(home) = home.filter(|value| !value.is_empty()) else {
                bail!("HOME is not set; set MUXDROME_HOME");
            };
            Ok(PathBuf::from(home).join(".config").join("muxdrome"))
        }
    }
}

pub fn config_path(root: &Path) -> PathBuf {
    root.join(FILE_NAME)
}

/// Read config for `doctor`. Missing file is success. Nothing is written.
pub fn doctor_report() -> Result<()> {
    report_root(&config_root()?)
}

fn report_root(root: &Path) -> Result<()> {
    let path = config_path(root);
    log::info!("config path {}", path.display());

    if !path.exists() {
        log::info!("config file missing");
        log::info!(
            "👉 You need to create {} with fields {FIELDS} (see config.example.toml)",
            path.display()
        );
        return Ok(());
    }
    if !path.is_file() {
        let msg = format!("config file {}: expected a file", path.display());
        log::error!("{msg}");
        bail!(msg);
    }

    let config = read_config_file(&path)?;
    log::info!("config file present");
    match &config.apple_id {
        Some(email) => log::info!("apple_id {email}"),
        None => log::info!("apple_id not set"),
    }
    if let Some(anisette) = config.anisette {
        log::info!("anisette {anisette}");
    }
    if let Some(url) = &config.anisette_url {
        log::info!("anisette_url {url}");
    }
    Ok(())
}

fn read_config_file(path: &Path) -> Result<Config> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| logged_error(format!("config file {}: {err}", path.display())))?;
    parse_config_text(&text)
        .map_err(|err| logged_error(format!("config file {}: {err}", path.display())))
}

fn parse_config_text(text: &str) -> Result<Config> {
    let file: ConfigFile = toml::from_str(text).map_err(|err| anyhow!(toml_problem(text, &err)))?;

    let apple_id = match file.apple_id {
        Some(value) => Some(required_text("apple_id", value)?),
        None => None,
    };
    let anisette = match file.anisette {
        Some(value) => Some(Anisette::parse(value.trim())?),
        None => None,
    };
    let anisette_url = match file.anisette_url {
        Some(value) => Some(required_text("anisette_url", value)?),
        None => None,
    };

    Ok(Config {
        apple_id,
        anisette,
        anisette_url,
    })
}

fn required_text(field: &str, value: String) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(field_error(field, "value is empty"));
    }
    Ok(value.to_string())
}

fn field_error(field: &str, detail: impl std::fmt::Display) -> anyhow::Error {
    anyhow!("config field {field}: {detail}")
}

fn logged_error(message: String) -> anyhow::Error {
    log::error!("{message}");
    anyhow!(message)
}

/// Parser text without the source line, so a rejected secret is not logged.
fn toml_problem(text: &str, err: &toml::de::Error) -> String {
    let message = err.message().replace(['\n', '\r'], " ");
    match err.span() {
        Some(span) => {
            let (line, column) = line_column(text, span.start);
            if let Some(field) = field_on_line(text, span.start) {
                format!(
                    "config field {field}: invalid toml at line {line}, column {column}: {message}"
                )
            } else {
                format!("invalid toml at line {line}, column {column}: {message}")
            }
        }
        None => format!("invalid toml: {message}"),
    }
}

fn field_on_line(text: &str, offset: usize) -> Option<&str> {
    let offset = offset.min(text.len());
    let line_start = text[..offset]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let line_end = text[offset..]
        .find('\n')
        .map(|index| offset + index)
        .unwrap_or(text.len());
    let line = text.get(line_start..line_end)?;
    let key = line.split_once('=')?.0.trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return None;
    }
    Some(key)
}

fn line_column(text: &str, offset: usize) -> (usize, usize) {
    let mut line = 1;
    let mut column = 1;
    for (index, ch) in text.char_indices() {
        if index >= offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muxdrome_home_is_used_as_given() {
        let root = root_from(
            Some(OsStr::new("/tmp/muxdrome-test")),
            Some(OsStr::new("/Users/someone")),
        )
        .unwrap();
        assert_eq!(root, PathBuf::from("/tmp/muxdrome-test"));
    }

    #[test]
    fn default_root_is_under_home_config() {
        let root = root_from(None, Some(OsStr::new("/Users/someone"))).unwrap();
        assert_eq!(root, PathBuf::from("/Users/someone/.config/muxdrome"));
    }

    #[test]
    fn empty_muxdrome_home_is_rejected() {
        let err = root_from(Some(OsStr::new("")), Some(OsStr::new("/Users/someone"))).unwrap_err();
        assert!(err.to_string().contains("MUXDROME_HOME"));
    }

    #[test]
    fn apple_id_only_is_valid() {
        let config = parse_config_text("apple_id = \"only-apple-id@example.com\"\n").unwrap();
        assert_eq!(
            config.apple_id.as_deref(),
            Some("only-apple-id@example.com")
        );
        assert_eq!(config.anisette, None);
        assert_eq!(config.anisette_url, None);
    }

    #[test]
    fn unknown_anisette_names_the_field() {
        let err = parse_config_text("anisette = \"nope\"\n").unwrap_err();
        let message = err.to_string();
        assert!(message.contains("anisette"), "{message}");
        assert!(message.contains("nope"), "{message}");
    }

    #[test]
    fn invalid_toml_names_the_broken_field() {
        let err = parse_config_text("apple_id = \n").unwrap_err();
        let message = err.to_string();
        assert!(message.contains("apple_id"), "{message}");
    }

    #[test]
    fn password_key_is_rejected_without_echoing_the_value() {
        let err = parse_config_text("password = \"secret-value\"\n").unwrap_err();
        let message = err.to_string();
        assert!(message.contains("password"), "{message}");
        assert!(!message.contains("secret-value"), "{message}");
    }

    #[test]
    fn example_config_parses() {
        let config = parse_config_text(include_str!("../../../config.example.toml")).unwrap();
        assert_eq!(config.apple_id.as_deref(), Some("dev@example.com"));
        assert_eq!(config.anisette, Some(Anisette::RemoteV3));
        assert_eq!(
            config.anisette_url.as_deref(),
            Some("https://anisette.example")
        );
    }

    #[test]
    fn missing_file_does_not_create_one() {
        let root =
            std::env::temp_dir().join(format!("muxdrome-config-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        report_root(&root).unwrap();
        assert!(std::fs::read_dir(&root).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
