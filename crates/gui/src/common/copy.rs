//! Shared window copy. Shells render these strings; they do not invent new ones.

pub const TITLE: &str = "muxdrome";
pub const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
pub const OFF: &str = "OFF";
pub const ON: &str = "ON";
pub const NO_DEVICE_SELECTED: &str = "No Device Selected";
pub const DEVICE_UNAVAILABLE: &str = "unavailable";
pub const USBMUXD_UNREACHABLE: &str = "usbmuxd unreachable";
pub const DEVICE_SEARCHING: &str = "Searching for devices…";
pub const DEVICE_WAITING: &str = "Waiting for a device to connect";
pub const DEVICE_SEARCH_UNAVAILABLE: &str = "Device search unavailable";
pub const DEVICE_SEARCH_HINT: &str = "Connect by USB or Wi-Fi.";
pub const DEVICE_SEARCH_ERROR: &str = "usbmuxd is unreachable. Check the connection and try again.";
pub const ACCOUNT_DISCONNECTED: &str = "Account disconnected";
pub const CLICK_TO_CONNECT: &str = "Click to connect Apple ID";
pub const DROP_IPA: &str = "Drop IPA here\nor click to choose";
pub const ONLY_IPA_FILES: &str = "Only IPA files are accepted";
pub const SIGN: &str = "Sign";
pub const SIGNING: &str = "Signing…";
pub const INSTALL: &str = "Install";
pub const INSTALL_SUCCESS: &str = "Install Successful";
pub const SIGN_PASSWORD_HINT: &str = "Enter the Apple ID password to continue signing.";
#[cfg(feature = "gpui")]
pub const ONE_IPA_AT_A_TIME: &str = "Choose one IPA file at a time";
#[cfg(not(target_os = "macos"))]
pub const FILE_PICKER_UNAVAILABLE: &str = "File selection is unavailable on this platform";
pub const NOT_CONNECTED: &str = "Not connected";
pub const CONNECT_TITLE: &str = "Connect Apple ID";
pub const APPLE_ID: &str = "Apple ID";
pub const PASSWORD: &str = "Password";
pub const PASSWORD_SAVED: &str = "Password is saved in the macOS keychain.";
pub const LOGIN: &str = "LOGIN";
pub const CONNECTING: &str = "Connecting…";
pub const BACK: &str = "Back";
pub const CONTINUE: &str = "Continue";
pub const ANISETTE_TITLE: &str = "Anisette URL";
pub const ANISETTE_HINT: &str =
    "These servers are tried automatically. Add another if you have one.";
pub const URL: &str = "URL";
pub const ADD: &str = "Add";
pub const EXTRAS: &str = "Yours";
pub const SUGGESTED: &str = "Suggested";
pub const REMOVE: &str = "×";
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
pub const DEVICE_ICON: &str = "📱";
pub const ACCOUNT_ICON: &str = "👤";
pub const ANISETTE_OK: &str = "✅";
pub const ANISETTE_FAIL: &str = "❌";

// Menu items
pub const MENU_DOCKER: &str = "Docker";
pub const MENU_CERTS: &str = "Certs";
pub const MENU_LOGS: &str = "Logs";
pub const MENU_ABOUT: &str = "About";
pub const LOGS_TITLE: &str = "Logs";
pub const LOGS_EMPTY: &str = "Waiting for log lines…";
pub const LOGS_COPY: &str = "Copy";
pub const LOGS_CLEAR: &str = "Clear";

// About page
pub const ABOUT_DESCRIPTION: &str =
    "A compact companion for Apple ID accounts and signing/installing IPA packages on your devices.";

pub fn about_text() -> String {
    format!("{}\n{}\n\n{}", TITLE, VERSION, ABOUT_DESCRIPTION)
}

// Certs page
pub const CERTS_TITLE: &str = "Certificates";
pub const CERTS_EMPTY: &str = "No certificates found";
pub const CERTS_LOADING: &str = "Loading certificates…";
pub const CERTS_CONNECT_HINT: &str = "Connect an Apple ID account to view certificates";
pub const CERTS_TEAM: &str = "Team";

// Revoke certificate
pub const CERTS_REVOKE: &str = "Revoke";
pub const CERTS_REVOKE_CONFIRM_TITLE: &str = "Revoke certificate?";
pub const CERTS_REVOKE_CONFIRM_HINT: &str =
    "Revoking invalidates every app signed with this certificate. You can sign again afterwards.";
pub const CERTS_REVOKING: &str = "Revoking…";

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

pub fn window_sign_error(message: &str) -> String {
    let message = message.trim();
    if message.is_empty() {
        return "Signing failed; retry".into();
    }

    let mut out = message.to_string();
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

#[cfg(test)]
mod tests {
    use super::window_sign_error;

    #[test]
    fn signing_error_keeps_all_lines() {
        assert_eq!(
            window_sign_error("Signing failed\nAdditional detail"),
            "Signing failed\nAdditional detail"
        );
    }
}
