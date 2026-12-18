//! Shared window copy. Shells render these strings; they do not invent new ones.

use super::status::mask_email;

pub const TITLE: &str = "muxdrome";
pub const LOADING_STATUS: &str = "Loading status…";
pub const REFRESH: &str = "Refresh";
pub const REFRESHING: &str = "Refreshing…";
pub const CONNECT: &str = "Connect Apple ID";
pub const DISCONNECT: &str = "Disconnect this account";
pub const CHOOSE_APPLE_ID: &str = "Choose Apple ID";
pub const NEW_EMAIL: &str = "Or type a new email";
pub const ANISETTE_TITLE: &str = "Anisette URL";
pub const ANISETTE_HINT: &str =
    "Required to connect an Apple ID account. Written to config.toml (not a secret).";
pub const PASSWORD_HINT: &str = "Password is stored in the keychain, not in config.toml.";
pub const PASSWORD_RETRY: &str = "Previous password was rejected. Enter the password again.";
pub const TWO_FACTOR_TITLE: &str = "Two-factor verification";
pub const SUBMIT_CODE: &str = "Submit code";
pub const RESEND: &str = "Resend";
pub const SEND_TO_DEVICES: &str = "Send to devices";
pub const CONTINUE: &str = "Continue";
pub const CANCEL: &str = "Cancel";

pub fn keep_current_account(email: &str) -> String {
    format!("Keep current ({})", mask_email(email))
}

pub fn account_choice_label(email: &str, current: Option<&str>) -> String {
    let mark = if current == Some(email) {
        " (current)"
    } else {
        ""
    };
    format!("{}{mark}", mask_email(email))
}

pub fn keep_current_anisette(url: &str) -> String {
    format!("Keep current ({url})")
}

pub fn password_title(email: &str) -> String {
    format!("Apple ID password for {}", mask_email(email))
}

pub fn sms_label(number: &str) -> String {
    format!("SMS {number}")
}

pub fn config_missing_banner(path: &std::path::Path, hint: &str) -> String {
    format!("Config file missing at {}. {hint}", path.display())
}
