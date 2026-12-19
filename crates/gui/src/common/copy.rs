//! Shared window copy. Shells render these strings; they do not invent new ones.

use super::status::mask_email;

pub const TITLE: &str = "muxdrome";
pub const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
pub const OFF: &str = "OFF";
pub const ON: &str = "ON";
pub const NO_DEVICE: &str = "No device";
pub const SELECT_DEVICE: &str = "Select a device";
pub const DEVICE_PLACEHOLDER: &str = "Device";
pub const USBMUXD_UNREACHABLE: &str = "usbmuxd unreachable";
pub const ACCOUNT_DISCONNECTED: &str = "Account disconnected";
pub const CLICK_TO_CONNECT: &str = "Click to connect Apple ID";
pub const DROP_IPA: &str = "Drop IPA here\nor click to choose";
pub const NOT_CONNECTED: &str = "Not connected";
pub const CONNECT_TITLE: &str = "Connect Apple ID";
pub const APPLE_ID: &str = "Apple ID";
pub const PASSWORD: &str = "Password";
pub const PASSWORD_SAVED: &str = "Password is saved in the macOS keychain.";
pub const LOGIN: &str = "LOGIN";
pub const CONNECTING: &str = "Connecting…";
pub const BACK: &str = "Back";
pub const CONTINUE: &str = "Continue";
pub const CHOOSE_APPLE_ID: &str = "Choose Apple ID";
pub const NEW_EMAIL: &str = "Or type a new email";
pub const ANISETTE_TITLE: &str = "Anisette URL";
pub const ANISETTE_HINT: &str = "Tap a server to fill the URL. You can still edit it.";
pub const URL: &str = "URL";
pub const SUGGESTED: &str = "Suggested";
pub const TWO_FACTOR_TITLE: &str = "Two-factor verification";
pub const TWO_FACTOR_WAIT: &str = "Enter the code sent to your device.";
pub const TWO_FACTOR_RESENT: &str = "Code resent. Enter the new code.";
pub const CODE: &str = "Code";
pub const CODE_PLACEHOLDER: &str = "6-digit code";
pub const SUBMIT: &str = "Submit";
pub const RESEND: &str = "Resend";
pub const CANCEL: &str = "Cancel";
pub const NEED_ANOTHER_WAY: &str = "Need another way";
pub const SEND_ANOTHER_WAY: &str = "Send code another way";
pub const SEND_TO_DEVICES: &str = "Send to trusted Apple devices";
pub const DISCONNECT_TITLE: &str = "Disconnect Apple ID?";
pub const DISCONNECT_HINT: &str = "You may need to sign in again, including 2FA.";
pub const DISCONNECT: &str = "Disconnect";
pub const TWO_FACTOR_BAD: &str = "Verification code incorrect. Try again.";
pub const TWO_FACTOR_UNKNOWN: &str = "Verification code incorrect. Choose another way.";
pub const EMPTY_EMAIL: &str = "Enter an Apple ID email.";
pub const EMPTY_PASSWORD: &str = "Enter the Apple ID password.";
pub const LOAD_ERROR: &str = "could not read status";
pub const CLOSE: &str = "×";
pub const MENU: &str = "☰";
pub const DEVICE_ICON: &str = "📱";
pub const ACCOUNT_ICON: &str = "👤";
pub const CHEVRON: &str = "▾";

#[allow(dead_code)]
pub fn keep_current_account(email: &str) -> String {
    format!("{} (current)", mask_email(email))
}

pub fn account_choice_label(email: &str, current: Option<&str>) -> String {
    let mark = if current == Some(email) {
        " (current)"
    } else {
        ""
    };
    format!("{}{mark}", mask_email(email))
}

pub fn sms_label(number: &str) -> String {
    format!("Send SMS to {number}")
}

pub fn anisette_host(url: &str) -> String {
    url.trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_string()
}

/// Map CLI / core copy onto the compact window. Keeps the first line only.
pub fn window_error(message: &str) -> String {
    let line = message.lines().next().unwrap_or(message).trim();
    if line.is_empty() {
        return "Apple ID account connect failed; retry".into();
    }
    let mut out = line.to_string();
    out = out.replace("; run muxdrome connect again", ". Try again.");
    out = out.replace("run muxdrome connect first", "connect an Apple ID account");
    out = out.replace("run muxdrome connect", "connect an Apple ID account");
    out = out.replace("anisette_url", "URL");
    if out.eq_ignore_ascii_case("verification code incorrect") {
        return TWO_FACTOR_BAD.into();
    }
    out
}

#[allow(dead_code)]
pub fn config_missing_banner(path: &std::path::Path, hint: &str) -> String {
    format!("Config file missing at {}. {hint}", path.display())
}
