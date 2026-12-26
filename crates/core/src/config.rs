//! Local non-secret settings.
//!
//! Root directory is `$MUXDROME_HOME`, or `~/.config/muxdrome/` when that
//! variable is unset. Reads `config.toml`; a missing file is treated as empty
//! so `connect` can create it from prompts (`apple_id` / `accounts` /
//! `anisette_url`).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Result};
use serde::Deserialize;

const FILE_NAME: &str = "config.toml";
const FIELDS: &str = "apple_id, accounts, anisette, anisette_url, anisette_urls";
const DEFAULT_ANISETTE: &str = "remote-v3";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Currently selected Apple ID.
    pub apple_id: Option<String>,
    /// Known Apple IDs (passwords stay in the keychain).
    pub accounts: Vec<String>,
    pub anisette: Option<Anisette>,
    pub anisette_url: Option<String>,
    /// Extra remote-v3 servers tried after `anisette_url` and before the built-in list.
    pub anisette_urls: Vec<String>,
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
    accounts: Vec<String>,
    #[serde(default)]
    anisette: Option<String>,
    #[serde(default)]
    anisette_url: Option<String>,
    #[serde(default)]
    anisette_urls: Vec<String>,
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

/// Directory for signed bundles and other local work products.
pub fn work_dir() -> Result<PathBuf> {
    Ok(config_root()?.join("work"))
}

/// Read config for `doctor`. Missing file is success. Nothing is written.
///
/// Returns the parsed config (empty when the file is absent) so callers can
/// add session / device summary without reloading.
pub fn doctor_report() -> Result<Config> {
    report_root(&config_root()?)
}

/// Path, presence, and parsed config without logging or writing.
///
/// GUI status uses this so the same file rules as `doctor` apply without a
/// second loader. Missing file yields an empty config.
pub fn inspect() -> Result<InspectedConfig> {
    inspect_root(&config_root()?)
}

/// Result of [`inspect`]: where the config lives and what it contains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectedConfig {
    pub path: PathBuf,
    pub present: bool,
    pub config: Config,
}

fn inspect_root(root: &Path) -> Result<InspectedConfig> {
    let path = config_path(root);
    if !path.exists() {
        return Ok(InspectedConfig {
            path,
            present: false,
            config: empty_config(),
        });
    }
    if !path.is_file() {
        bail!("config file {}: expected a file", path.display());
    }
    let config = read_config_file(&path)?;
    Ok(InspectedConfig {
        path,
        present: true,
        config,
    })
}

/// Load `config.toml` for commands that need settings.
///
/// A missing file yields an empty config; `connect` creates it when the user
/// answers prompts. A path that exists but is not a regular file is still an
/// error.
pub fn load() -> Result<(PathBuf, Config)> {
    let root = config_root()?;
    let path = config_path(&root);
    let config = load_from(&path)?;
    Ok((path, config))
}

fn empty_config() -> Config {
    Config {
        apple_id: None,
        accounts: Vec::new(),
        anisette: None,
        anisette_url: None,
        anisette_urls: Vec::new(),
    }
}

pub(crate) fn load_from(path: &Path) -> Result<Config> {
    if !path.exists() {
        log::info!(
            "config file missing at {}; run muxdrome connect to connect an Apple ID account (fields {FIELDS})",
            path.display()
        );
        return Ok(empty_config());
    }
    if !path.is_file() {
        let msg = format!("config file {}: expected a file", path.display());
        log::error!("{msg}");
        bail!(msg);
    }
    read_config_file(path)
}

/// Set the current Apple ID and ensure it appears in `accounts`.
///
/// Creates the config directory and file when they do not exist yet.
pub fn set_current_account(path: &Path, email: &str) -> Result<()> {
    let email = required_text("apple_id", email.to_string())?;
    let (text, created) = read_config_text_or_empty(path)?;
    let parsed = parse_config_text(&text)
        .map_err(|err| logged_error(format!("config file {}: {err}", path.display())))?;

    let mut accounts = parsed.accounts;
    if !accounts.iter().any(|item| item == &email) {
        accounts.push(email.clone());
    }

    let mut updated = replace_or_insert_field(&text, "apple_id", &email);
    updated = replace_or_insert_string_array(&updated, "accounts", &accounts);
    updated = ensure_default_anisette(&updated);
    let check = parse_config_text(&updated)
        .map_err(|err| logged_error(format!("config file {}: {err}", path.display())))?;
    if check.apple_id.as_deref() != Some(email.as_str())
        || !check.accounts.iter().any(|item| item == &email)
    {
        let msg = format!(
            "config file {}: failed to set current account",
            path.display()
        );
        log::error!("{msg}");
        bail!(msg);
    }
    write_config_file(path, &updated)?;
    if created {
        log::info!("created config file {}", path.display());
    }
    Ok(())
}

/// Update `anisette_url` in place, keeping comments and other fields.
///
/// Creates the config directory and file when they do not exist yet.
pub fn set_anisette_url(path: &Path, url: &str) -> Result<()> {
    set_toml_string(path, "anisette_url", url, |parsed, value| {
        parsed.anisette_url.as_deref() == Some(value)
    })
}

/// Replace `anisette_urls` in place, keeping comments and other fields.
///
/// Creates the config directory and file when they do not exist yet.
pub fn set_anisette_urls(path: &Path, urls: &[String]) -> Result<()> {
    let mut extras = Vec::new();
    for url in urls {
        let url = required_text("anisette_urls", url.clone())?;
        let url = url.trim_end_matches('/').to_string();
        if !extras
            .iter()
            .any(|item: &String| item.eq_ignore_ascii_case(&url))
        {
            extras.push(url);
        }
    }
    let (text, created) = read_config_text_or_empty(path)?;
    let mut updated = replace_or_insert_string_array(&text, "anisette_urls", &extras);
    updated = ensure_default_anisette(&updated);
    let parsed = parse_config_text(&updated)
        .map_err(|err| logged_error(format!("config file {}: {err}", path.display())))?;
    if parsed.anisette_urls != extras {
        let msg = format!(
            "config file {}: failed to set anisette_urls",
            path.display()
        );
        log::error!("{msg}");
        bail!(msg);
    }
    write_config_file(path, &updated)?;
    if created {
        log::info!("created config file {}", path.display());
    }
    Ok(())
}

fn set_toml_string(
    path: &Path,
    field: &str,
    value: &str,
    check: impl Fn(&Config, &str) -> bool,
) -> Result<()> {
    let value = required_text(field, value.to_string())?;
    let (text, created) = read_config_text_or_empty(path)?;
    let mut updated = replace_or_insert_field(&text, field, &value);
    updated = ensure_default_anisette(&updated);
    let parsed = parse_config_text(&updated)
        .map_err(|err| logged_error(format!("config file {}: {err}", path.display())))?;
    if !check(&parsed, &value) {
        let msg = format!("config file {}: failed to set {field}", path.display());
        log::error!("{msg}");
        bail!(msg);
    }
    write_config_file(path, &updated)?;
    if created {
        log::info!("created config file {}", path.display());
    }
    Ok(())
}

/// Read existing text, or empty string when the file is absent.
fn read_config_text_or_empty(path: &Path) -> Result<(String, bool)> {
    if !path.exists() {
        return Ok((String::new(), true));
    }
    if !path.is_file() {
        let msg = format!("config file {}: expected a file", path.display());
        log::error!("{msg}");
        bail!(msg);
    }
    let text = std::fs::read_to_string(path)
        .map_err(|err| logged_error(format!("config file {}: {err}", path.display())))?;
    Ok((text, false))
}

fn write_config_file(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| {
                logged_error(format!("config directory {}: {err}", parent.display()))
            })?;
        }
    }
    std::fs::write(path, text)
        .map_err(|err| logged_error(format!("config file {}: {err}", path.display())))
}

/// Insert `anisette = "remote-v3"` when the field is absent (new or partial file).
fn ensure_default_anisette(text: &str) -> String {
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    if find_field_block(&lines, "anisette").is_some() {
        return text.to_string();
    }
    replace_or_insert_field(text, "anisette", DEFAULT_ANISETTE)
}

fn replace_or_insert_field(text: &str, field: &str, value: &str) -> String {
    let quoted = toml_basic_string(value);
    let new_line = format!("{field} = {quoted}");
    let mut replaced = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| {
            if !replaced && is_field_assignment(line, field) {
                replaced = true;
                new_line.clone()
            } else {
                line.to_string()
            }
        })
        .collect();

    if !replaced {
        // Keep a leading comment block together; insert before the first real
        // assignment, otherwise at the top.
        let insert_at = insert_index_for_field(&lines);
        lines.insert(insert_at, new_line);
        if insert_at + 1 < lines.len() && !lines[insert_at + 1].trim().is_empty() {
            lines.insert(insert_at + 1, String::new());
        }
    }

    let mut out = lines.join("\n");
    if text.ends_with('\n') || text.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

fn is_field_assignment(line: &str, field: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return false;
    }
    let Some((key, _)) = trimmed.split_once('=') else {
        return false;
    };
    key.trim() == field
}

fn insert_index_for_field(lines: &[String]) -> usize {
    let mut index = 0;
    while index < lines.len() {
        let trimmed = lines[index].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            index += 1;
            continue;
        }
        break;
    }
    index
}

fn replace_or_insert_string_array(text: &str, field: &str, values: &[String]) -> String {
    let block = format_string_array(field, values);
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut out_lines: Vec<String> = Vec::with_capacity(lines.len() + values.len() + 2);

    if let Some((start, end)) = find_field_block(&lines, field) {
        out_lines.extend(lines.iter().take(start).cloned());
        out_lines.extend(block.lines().map(str::to_string));
        out_lines.extend(lines.iter().skip(end + 1).cloned());
    } else {
        let mut insert_at = insert_index_for_field(&lines);
        if field == "anisette_urls" {
            if let Some((_, end)) = find_field_block(&lines, "anisette_url") {
                insert_at = end + 1;
            } else if let Some((_, end)) = find_field_block(&lines, "anisette") {
                insert_at = end + 1;
            }
        } else if let Some((_, apple_end)) = find_field_block(&lines, "apple_id") {
            // Prefer placing accounts right after apple_id when present.
            insert_at = apple_end + 1;
        }
        out_lines.extend(lines.iter().take(insert_at).cloned());
        if insert_at > 0
            && !out_lines
                .last()
                .map(|line| line.trim().is_empty())
                .unwrap_or(true)
        {
            // keep a blank line only when the next section isn't already blank
        }
        out_lines.extend(block.lines().map(str::to_string));
        if insert_at < lines.len() && !lines[insert_at].trim().is_empty() {
            out_lines.push(String::new());
        }
        out_lines.extend(lines.iter().skip(insert_at).cloned());
    }

    let mut out = out_lines.join("\n");
    if text.ends_with('\n') || text.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

fn format_string_array(field: &str, values: &[String]) -> String {
    if values.is_empty() {
        return format!("{field} = []");
    }
    let mut out = format!("{field} = [\n");
    for value in values {
        out.push_str("  ");
        out.push_str(&toml_basic_string(value));
        out.push_str(",\n");
    }
    out.push(']');
    out
}

/// Inclusive line range of a top-level assignment, including multiline arrays.
fn find_field_block(lines: &[String], field: &str) -> Option<(usize, usize)> {
    for (index, line) in lines.iter().enumerate() {
        if !is_field_assignment(line, field) {
            continue;
        }
        if bracket_balance(line) >= 0 && line.contains(']') {
            return Some((index, index));
        }
        let mut depth = bracket_balance(line);
        for end in (index + 1)..lines.len() {
            depth += bracket_balance(&lines[end]);
            if depth <= 0 {
                return Some((index, end));
            }
        }
        return Some((index, index));
    }
    None
}

fn bracket_balance(line: &str) -> i32 {
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for ch in line.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
    }
    depth
}

fn toml_basic_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn report_root(root: &Path) -> Result<Config> {
    let path = config_path(root);
    log::info!("config path {}", path.display());

    if !path.exists() {
        log::info!("config file missing");
        log::info!(
            "👉 Run muxdrome connect to connect an Apple ID account and write {} with fields {FIELDS} (see config.example.toml)",
            path.display()
        );
        return Ok(empty_config());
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
    if config.accounts.is_empty() {
        log::info!("accounts (none)");
    } else {
        log::info!("accounts {}", config.accounts.join(", "));
    }
    if let Some(anisette) = config.anisette {
        log::info!("anisette_provider {anisette}");
    }
    if let Some(url) = &config.anisette_url {
        log::info!("anisette_url {url}");
    }
    if config.anisette_urls.is_empty() {
        log::info!("anisette_urls (none)");
    } else {
        log::info!("anisette_urls {}", config.anisette_urls.join(", "));
    }
    Ok(config)
}

fn read_config_file(path: &Path) -> Result<Config> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| logged_error(format!("config file {}: {err}", path.display())))?;
    parse_config_text(&text)
        .map_err(|err| logged_error(format!("config file {}: {err}", path.display())))
}

fn parse_config_text(text: &str) -> Result<Config> {
    let file: ConfigFile = toml::from_str(text).map_err(|err| anyhow!(toml_problem(text, &err)))?;

    let mut accounts = Vec::new();
    for value in file.accounts {
        let email = required_text("accounts", value)?;
        if !accounts.iter().any(|item| item == &email) {
            accounts.push(email);
        }
    }

    let apple_id = match file.apple_id {
        Some(value) => {
            let email = required_text("apple_id", value)?;
            if !accounts.iter().any(|item| item == &email) {
                accounts.insert(0, email.clone());
            }
            Some(email)
        }
        None => accounts.first().cloned(),
    };

    let anisette = match file.anisette {
        Some(value) => Some(Anisette::parse(value.trim())?),
        None => None,
    };
    let anisette_url = match file.anisette_url {
        Some(value) => Some(required_text("anisette_url", value)?),
        None => None,
    };
    let mut anisette_urls = Vec::new();
    for value in file.anisette_urls {
        let url = required_text("anisette_urls", value)?;
        let url = url.trim_end_matches('/').to_string();
        if !anisette_urls
            .iter()
            .any(|item: &String| item.eq_ignore_ascii_case(&url))
        {
            anisette_urls.push(url);
        }
    }

    Ok(Config {
        apple_id,
        accounts,
        anisette,
        anisette_url,
        anisette_urls,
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
    fn work_dir_is_under_config_root() {
        let root = root_from(
            Some(OsStr::new("/tmp/muxdrome-test")),
            Some(OsStr::new("/Users/someone")),
        )
        .unwrap();
        assert_eq!(root.join("work"), PathBuf::from("/tmp/muxdrome-test/work"));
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
        assert_eq!(
            config.accounts,
            vec!["only-apple-id@example.com".to_string()]
        );
        assert_eq!(config.anisette, None);
        assert_eq!(config.anisette_url, None);
        assert!(config.anisette_urls.is_empty());
    }

    #[test]
    fn accounts_list_sets_current_from_first_when_apple_id_missing() {
        let config =
            parse_config_text("accounts = [\"one@example.com\", \"two@example.com\"]\n").unwrap();
        assert_eq!(config.apple_id.as_deref(), Some("one@example.com"));
        assert_eq!(
            config.accounts,
            vec!["one@example.com".to_string(), "two@example.com".to_string()]
        );
    }

    #[test]
    fn apple_id_not_in_accounts_is_prepended() {
        let config = parse_config_text(
            "apple_id = \"current@example.com\"\naccounts = [\"other@example.com\"]\n",
        )
        .unwrap();
        assert_eq!(config.apple_id.as_deref(), Some("current@example.com"));
        assert_eq!(
            config.accounts,
            vec![
                "current@example.com".to_string(),
                "other@example.com".to_string()
            ]
        );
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
        assert_eq!(
            config.accounts,
            vec![
                "dev@example.com".to_string(),
                "other@example.com".to_string()
            ]
        );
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
        let inspected = inspect_root(&root).unwrap();
        assert!(!inspected.present);
        assert_eq!(inspected.path, config_path(&root));
        assert!(std::fs::read_dir(&root).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn load_from_missing_file_returns_empty() {
        let root = std::env::temp_dir().join(format!(
            "muxdrome-config-load-missing-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = config_path(&root);
        let config = load_from(&path).unwrap();
        assert_eq!(config, empty_config());
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn set_current_account_creates_missing_file_and_parent() {
        let root =
            std::env::temp_dir().join(format!("muxdrome-config-create-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // Parent directory intentionally absent.
        let path = config_path(&root);
        assert!(!root.exists());
        set_current_account(&path, "new@example.com").unwrap();
        assert!(path.is_file());
        let text = std::fs::read_to_string(&path).unwrap();
        let config = parse_config_text(&text).unwrap();
        assert_eq!(config.apple_id.as_deref(), Some("new@example.com"));
        assert_eq!(config.accounts, vec!["new@example.com".to_string()]);
        assert_eq!(config.anisette, Some(Anisette::RemoteV3));
        assert!(text.contains("anisette = \"remote-v3\""));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn set_anisette_url_creates_missing_file() {
        let root =
            std::env::temp_dir().join(format!("muxdrome-config-create-ani-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let path = config_path(&root);
        set_anisette_url(&path, "https://mac-ani.jkcoxson.com").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let config = parse_config_text(&text).unwrap();
        assert_eq!(
            config.anisette_url.as_deref(),
            Some("https://mac-ani.jkcoxson.com")
        );
        assert_eq!(config.anisette, Some(Anisette::RemoteV3));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn set_anisette_urls_writes_extras() {
        let root = std::env::temp_dir().join(format!(
            "muxdrome-config-extras-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let path = config_path(&root);
        set_anisette_urls(
            &path,
            &[
                "https://ani.example.test".into(),
                "https://ani.example.test/".into(),
            ],
        )
        .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let config = parse_config_text(&text).unwrap();
        assert_eq!(
            config.anisette_urls,
            vec!["https://ani.example.test".to_string()]
        );
        assert!(text.contains("anisette_urls = ["));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn replace_apple_id_keeps_comments() {
        let text = include_str!("../../../config.example.toml");
        let updated = replace_or_insert_field(text, "apple_id", "new@example.com");
        assert!(updated.contains("apple_id = \"new@example.com\""));
        assert!(updated.contains("# 当前选中的 Apple ID"));
        assert!(updated.contains("anisette = \"remote-v3\""));
        let config = parse_config_text(&updated).unwrap();
        assert_eq!(config.apple_id.as_deref(), Some("new@example.com"));
    }

    #[test]
    fn insert_apple_id_when_missing() {
        let text = "anisette = \"remote-v3\"\nanisette_url = \"https://ani.example\"\n";
        let updated = replace_or_insert_field(text, "apple_id", "only@example.com");
        let config = parse_config_text(&updated).unwrap();
        assert_eq!(config.apple_id.as_deref(), Some("only@example.com"));
        assert!(updated.contains("anisette = \"remote-v3\""));
    }

    #[test]
    fn set_current_account_updates_accounts_list() {
        let root =
            std::env::temp_dir().join(format!("muxdrome-config-accounts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = config_path(&root);
        std::fs::write(
            &path,
            "apple_id = \"old@example.com\"\nanisette = \"remote-v3\"\n",
        )
        .unwrap();
        set_current_account(&path, "fresh@example.com").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let config = parse_config_text(&text).unwrap();
        assert_eq!(config.apple_id.as_deref(), Some("fresh@example.com"));
        assert!(config.accounts.contains(&"old@example.com".to_string()));
        assert!(config.accounts.contains(&"fresh@example.com".to_string()));
        assert!(text.contains("accounts = ["));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn replace_anisette_url_keeps_comments() {
        let text = include_str!("../../../config.example.toml");
        let updated = replace_or_insert_field(text, "anisette_url", "https://mac-ani.jkcoxson.com");
        assert!(updated.contains("anisette_url = \"https://mac-ani.jkcoxson.com\""));
        assert!(updated.contains("# 上次连接成功的 Anisette v3 地址"));
        // Placeholder may remain in comments; the assignment must be updated.
        assert!(!updated.contains("anisette_url = \"https://anisette.example\""));
        let config = parse_config_text(&updated).unwrap();
        assert_eq!(
            config.anisette_url.as_deref(),
            Some("https://mac-ani.jkcoxson.com")
        );
    }

    #[test]
    fn set_apple_id_writes_file() {
        let root =
            std::env::temp_dir().join(format!("muxdrome-config-set-apple-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = config_path(&root);
        std::fs::write(
            &path,
            "# keep me\napple_id = \"old@example.com\"\nanisette = \"remote-v3\"\n",
        )
        .unwrap();
        set_current_account(&path, "fresh@example.com").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# keep me"));
        assert!(text.contains("apple_id = \"fresh@example.com\""));
        assert!(text.contains("old@example.com")); // remains in accounts
        assert!(text.contains("fresh@example.com"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
