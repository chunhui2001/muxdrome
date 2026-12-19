//! Shared GUI controller: compact window screens, connect, quit, and prompts.
//!
//! Shells own widgets and redraw. This module owns the state machine and
//! core calls. It does not import gpui-kit or iced.

use muxdrome_core::{DoctorSnapshot, TwoFactorCallbackResponse};

use super::account::{account_connected, known_accounts};
use super::copy::{self, window_error};
use super::interact::{GuiBridge, Prompt};
use super::status::log_snapshot;

pub const WINDOW_WIDTH: f32 = 240.0;
pub const HOME_HEIGHT: f32 = 300.0;
pub const FORM_HEIGHT: f32 = 340.0;
pub const TALL_HEIGHT: f32 = 400.0;

/// Compact-window screens for iteration 6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Home,
    ConfirmDisconnect,
    ChooseAccount,
    Login,
    Anisette,
    TwoFactor,
}

impl Screen {
    pub fn height(self, two_factor_methods: bool) -> f32 {
        match self {
            Self::Home | Self::ConfirmDisconnect => HOME_HEIGHT,
            Self::Anisette => TALL_HEIGHT,
            Self::TwoFactor if two_factor_methods => TALL_HEIGHT,
            _ => FORM_HEIGHT,
        }
    }
}

/// Window-visible GUI state shared by every shell.
pub struct GuiApp {
    pub loading: bool,
    pub busy: bool,
    pub snapshot: Option<DoctorSnapshot>,
    pub error: Option<String>,
    pub bridge: GuiBridge,
    pub prompt: Option<Prompt>,
    prompt_key: String,
    pub screen: Screen,
    pub accounts: Vec<String>,
    pub current_account: Option<String>,
    pub login_email: String,
    pub anisette_draft: String,
    pub two_factor_resent: bool,
    pub two_factor_methods: bool,
    pending_email: Option<String>,
    pending_password: Option<String>,
    user_cancelled: bool,
}

impl Default for GuiApp {
    fn default() -> Self {
        Self {
            loading: false,
            busy: false,
            snapshot: None,
            error: None,
            bridge: GuiBridge::new(),
            prompt: None,
            prompt_key: String::new(),
            screen: Screen::Home,
            accounts: Vec::new(),
            current_account: None,
            login_email: String::new(),
            anisette_draft: String::new(),
            two_factor_resent: false,
            two_factor_methods: false,
            pending_email: None,
            pending_password: None,
            user_cancelled: false,
        }
    }
}

impl GuiApp {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn window_height(&self) -> f32 {
        self.screen.height(self.two_factor_methods)
    }

    pub fn account_on(&self) -> bool {
        self.snapshot
            .as_ref()
            .map(account_connected)
            .unwrap_or(false)
    }

    pub fn account_footer(&self) -> String {
        if self.account_on() {
            self.snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.apple_id.as_deref())
                .map(super::status::mask_email)
                .unwrap_or_else(|| copy::NOT_CONNECTED.into())
        } else {
            copy::NOT_CONNECTED.into()
        }
    }

    /// Iteration 6 placeholder. Full dropdown lands in iteration 7.
    pub fn device_row_label(&self) -> &'static str {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return copy::NO_DEVICE;
        };
        if !snapshot.usbmuxd_reachable {
            return copy::USBMUXD_UNREACHABLE;
        }
        match snapshot.devices_total {
            0 => copy::NO_DEVICE,
            1 => copy::DEVICE_PLACEHOLDER,
            _ => copy::SELECT_DEVICE,
        }
    }

    /// Start a status refresh if one is not already running.
    pub fn begin_refresh(&mut self) -> bool {
        if self.loading {
            return false;
        }
        self.loading = true;
        true
    }

    pub fn finish_refresh(&mut self, result: Result<DoctorSnapshot, String>) {
        self.loading = false;
        match result {
            Ok(snapshot) => {
                log_snapshot(&snapshot);
                self.snapshot = Some(snapshot);
            }
            Err(detail) => {
                log::error!("gui status failed");
                log::debug!("gui status: {detail}");
                if self.screen == Screen::Home {
                    self.error = Some(copy::LOAD_ERROR.into());
                }
            }
        }
    }

    /// OFF switch, footer account entry, or the disconnected drop area.
    pub fn open_connect_wizard(&mut self) {
        if self.busy {
            return;
        }
        self.error = None;
        let (current, accounts) = known_accounts();
        self.current_account = current.clone();
        self.login_email = current.unwrap_or_default();
        self.accounts = accounts;
        self.two_factor_resent = false;
        self.two_factor_methods = false;
        if self.accounts.len() > 1 {
            self.screen = Screen::ChooseAccount;
        } else {
            if self.login_email.is_empty() {
                if let Some(email) = self.accounts.first() {
                    self.login_email = email.clone();
                }
            }
            self.screen = Screen::Login;
        }
    }

    pub fn pick_account(&mut self, email: String) {
        self.login_email = email;
        self.error = None;
        self.screen = Screen::Login;
    }

    pub fn continue_new_email(&mut self, email: String) -> bool {
        let email = email.trim().to_string();
        if email.is_empty() {
            self.error = Some(copy::EMPTY_EMAIL.into());
            return false;
        }
        self.pick_account(email);
        true
    }

    pub fn back_from_wizard(&mut self) {
        if self.busy {
            return;
        }
        self.error = None;
        self.screen = Screen::Home;
    }

    /// LOGIN: start core connect and auto-answer account / password prompts.
    pub fn begin_login(&mut self, email: String, password: String) -> Option<GuiBridge> {
        if self.busy {
            return None;
        }
        let email = email.trim().to_string();
        if email.is_empty() {
            self.error = Some(copy::EMPTY_EMAIL.into());
            return None;
        }
        if password.is_empty() {
            self.error = Some(copy::EMPTY_PASSWORD.into());
            return None;
        }
        self.login_email = email.clone();
        self.pending_email = Some(email);
        self.pending_password = Some(password);
        self.busy = true;
        self.error = None;
        self.user_cancelled = false;
        self.screen = Screen::Login;
        self.bridge.reset();
        self.prompt = None;
        self.prompt_key.clear();
        Some(self.bridge.clone())
    }

    pub fn finish_connect(&mut self, result: Result<(), String>) {
        self.busy = false;
        self.prompt = None;
        self.prompt_key.clear();
        self.pending_email = None;
        self.pending_password = None;
        self.two_factor_resent = false;
        self.two_factor_methods = false;
        if self.user_cancelled {
            self.user_cancelled = false;
            self.error = None;
            self.screen = Screen::Login;
            return;
        }
        match result {
            Ok(()) => {
                self.error = None;
                self.screen = Screen::Home;
            }
            Err(message) => {
                log::error!("{}", window_error(&message));
                self.error = Some(window_error(&message));
                if message_looks_like_anisette(&message) {
                    self.screen = Screen::Anisette;
                } else {
                    self.screen = Screen::Login;
                }
            }
        }
    }

    pub fn click_on(&mut self) {
        if self.busy || !self.account_on() {
            return;
        }
        self.error = None;
        self.screen = Screen::ConfirmDisconnect;
    }

    pub fn cancel_disconnect(&mut self) {
        self.screen = Screen::Home;
    }

    pub fn begin_disconnect(&mut self) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        self.error = None;
        true
    }

    pub fn finish_disconnect(&mut self, result: Result<String, String>) {
        self.busy = false;
        match result {
            Ok(_) => {
                self.error = None;
                self.screen = Screen::Home;
            }
            Err(message) => {
                log::error!("{}", window_error(&message));
                self.error = Some(window_error(&message));
                self.screen = Screen::Home;
            }
        }
    }

    /// Poll the connect worker. Auto-answers account / first password prompts.
    pub fn poll_worker(&mut self) -> WorkerPoll {
        if !self.busy {
            return WorkerPoll::default();
        }
        let next = self.bridge.take_prompt();
        if let Some(prompt) = next.as_ref() {
            if self.try_auto_answer(prompt) {
                self.prompt = None;
                self.prompt_key.clear();
                return WorkerPoll {
                    prompt_changed: true,
                    error_changed: false,
                };
            }
        }
        let key = next.as_ref().map(prompt_key).unwrap_or_default();
        let mut poll = WorkerPoll::default();
        if key != self.prompt_key {
            self.prompt_key = key;
            self.prompt = next;
            self.apply_prompt_screen();
            poll.prompt_changed = true;
        }
        if let Some(message) = self.bridge.last_error() {
            let mapped = window_error(&message);
            if self.error.as_ref() != Some(&mapped) {
                self.error = Some(mapped);
                poll.error_changed = true;
            }
        }
        poll
    }

    fn try_auto_answer(&mut self, prompt: &Prompt) -> bool {
        match prompt {
            Prompt::ConnectAccount { .. } => {
                if let Some(email) = self.pending_email.clone() {
                    self.bridge.submit_text(email);
                    true
                } else {
                    false
                }
            }
            Prompt::Password { retry, .. } => {
                if *retry {
                    self.pending_password = None;
                    return false;
                }
                if let Some(password) = self.pending_password.take() {
                    self.bridge.submit_text(password);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn apply_prompt_screen(&mut self) {
        let Some(prompt) = self.prompt.as_ref() else {
            return;
        };
        match prompt {
            Prompt::ConnectAccount { current, accounts } => {
                self.current_account = current.clone();
                self.accounts = accounts.clone();
                self.screen = Screen::ChooseAccount;
            }
            Prompt::Password { email, retry } => {
                self.login_email = email.clone();
                self.screen = Screen::Login;
                if *retry && self.error.is_none() {
                    self.error = Some(window_error(muxdrome_core::PASSWORD_REJECTED));
                }
            }
            Prompt::Anisette { current, .. } => {
                if let Some(url) = current {
                    if self.anisette_draft.is_empty() {
                        self.anisette_draft = url.clone();
                    }
                }
                self.screen = Screen::Anisette;
            }
            Prompt::TwoFactor { params } => {
                if self.two_factor_resent {
                    // Keep the flag so Need another way stays visible.
                } else {
                    self.two_factor_methods = false;
                }
                if !params.can_resend {
                    self.two_factor_resent = true;
                }
                if let Some(error) = &params.error {
                    self.error = Some(window_error(error));
                } else if !self.two_factor_resent {
                    self.error = None;
                }
                self.screen = Screen::TwoFactor;
            }
            Prompt::ExistingAccount { .. } | Prompt::Text { .. } => {}
        }
    }

    /// Shells compare this to decide whether widget prefill must run again.
    #[allow(dead_code)]
    pub fn prompt_key(&self) -> &str {
        &self.prompt_key
    }

    #[allow(dead_code)]
    pub fn is_password_prompt(&self) -> bool {
        matches!(self.prompt, Some(Prompt::Password { .. }))
    }

    /// Prefill for Anisette URL or current Apple ID email.
    #[allow(dead_code)]
    pub fn prompt_prefill(&self) -> Option<String> {
        match &self.prompt {
            Some(Prompt::Anisette {
                current: Some(url), ..
            }) => Some(url.clone()),
            Some(Prompt::ConnectAccount {
                current: Some(email),
                ..
            }) => Some(email.clone()),
            Some(Prompt::Password { email, .. }) => Some(email.clone()),
            _ => None,
        }
    }

    pub fn submit_text(&mut self, value: String) {
        if self.screen == Screen::Anisette {
            self.anisette_draft = value.clone();
        }
        self.bridge.submit_text(value);
        self.clear_prompt();
    }

    #[allow(dead_code)]
    pub fn pick(&mut self, value: String) {
        self.bridge.submit_text(value);
        self.clear_prompt();
    }

    pub fn fill_anisette(&mut self, url: String) {
        self.anisette_draft = url;
        self.error = None;
    }

    pub fn submit_anisette(&mut self) {
        let url = self.anisette_draft.clone();
        self.submit_text(url);
    }

    pub fn cancel_connect(&mut self) {
        if !self.busy {
            self.back_from_wizard();
            return;
        }
        self.user_cancelled = true;
        self.bridge.cancel();
        self.clear_prompt();
    }

    pub fn submit_two_factor(&mut self, response: TwoFactorCallbackResponse) {
        match &response {
            TwoFactorCallbackResponse::ResendCode => {
                self.two_factor_resent = true;
                self.two_factor_methods = false;
            }
            TwoFactorCallbackResponse::SendToDevices | TwoFactorCallbackResponse::SendSms(_) => {
                self.two_factor_methods = false;
            }
            TwoFactorCallbackResponse::Abort => {
                self.user_cancelled = true;
            }
            TwoFactorCallbackResponse::SubmitCode(_) => {}
        }
        self.bridge.submit_two_factor(response);
        self.clear_prompt();
    }

    pub fn open_two_factor_methods(&mut self) {
        self.two_factor_methods = true;
    }

    pub fn two_factor_wait_text(&self) -> String {
        if let Some(Prompt::TwoFactor { params }) = &self.prompt {
            if self.two_factor_resent && params.error.is_none() {
                return copy::TWO_FACTOR_RESENT.into();
            }
            if params.wait.is_empty() {
                return copy::TWO_FACTOR_WAIT.into();
            }
            return params.wait.clone();
        }
        copy::TWO_FACTOR_WAIT.into()
    }

    pub fn show_need_another_way(&self) -> bool {
        self.screen == Screen::TwoFactor && self.two_factor_resent && !self.two_factor_methods
    }

    fn clear_prompt(&mut self) {
        self.prompt = None;
        self.prompt_key.clear();
    }
}

fn message_looks_like_anisette(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("anisette")
}

/// Result of polling the connect worker.
#[derive(Default)]
pub struct WorkerPoll {
    pub prompt_changed: bool,
    pub error_changed: bool,
}

impl WorkerPoll {
    #[allow(dead_code)]
    pub fn any(&self) -> bool {
        self.prompt_changed || self.error_changed
    }
}

pub fn prompt_key(prompt: &Prompt) -> String {
    match prompt {
        Prompt::ConnectAccount { .. } => "connect-account".into(),
        Prompt::ExistingAccount { .. } => "existing-account".into(),
        Prompt::Anisette { current, .. } => {
            format!("anisette:{}", current.clone().unwrap_or_default())
        }
        Prompt::Password { email, retry } => format!("password:{email}:{retry}"),
        Prompt::TwoFactor { params } => format!("2fa:{}:{:?}", params.wait, params.error),
        Prompt::Text { prompt } => format!("text:{prompt}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use muxdrome_core::KeychainSession;

    fn snapshot(session: KeychainSession, apple_id: Option<&str>) -> DoctorSnapshot {
        DoctorSnapshot {
            config_path: "/tmp/muxdrome-gui-test/config.toml".into(),
            config_present: apple_id.is_some(),
            apple_id: apple_id.map(str::to_string),
            session,
            usbmuxd_reachable: true,
            devices_total: 0,
            devices_usb: 0,
            isideload_version: "test",
            idevice_version: "test",
        }
    }

    #[test]
    fn missing_session_stays_on_off_home() {
        let mut app = GuiApp::new();
        app.finish_refresh(Ok(snapshot(
            KeychainSession::Missing,
            Some("dev@example.com"),
        )));
        assert_eq!(app.screen, Screen::Home);
        assert!(!app.account_on());
        assert_eq!(app.account_footer(), copy::NOT_CONNECTED);
        assert_eq!(app.device_row_label(), copy::NO_DEVICE);
    }

    #[test]
    fn present_session_is_on_home() {
        let mut app = GuiApp::new();
        app.finish_refresh(Ok(snapshot(
            KeychainSession::Present,
            Some("dev@example.com"),
        )));
        assert!(app.account_on());
        assert_eq!(app.account_footer(), "d***@example.com");
    }

    #[test]
    fn begin_login_requires_password() {
        let mut app = GuiApp::new();
        assert!(app
            .begin_login("dev@example.com".into(), String::new())
            .is_none());
        assert_eq!(app.error.as_deref(), Some(copy::EMPTY_PASSWORD));
    }

    #[test]
    fn window_heights_match_the_confirmed_sizes() {
        assert_eq!(Screen::Home.height(false), 300.0);
        assert_eq!(Screen::ConfirmDisconnect.height(false), 300.0);
        assert_eq!(Screen::Login.height(false), 340.0);
        assert_eq!(Screen::TwoFactor.height(false), 340.0);
        assert_eq!(Screen::TwoFactor.height(true), 400.0);
        assert_eq!(Screen::Anisette.height(false), 400.0);
    }

    #[test]
    fn window_error_keeps_first_line_and_drops_cli_command() {
        let mapped = window_error(
            "Apple ID password or account rejected; run muxdrome connect again\nstack",
        );
        assert_eq!(mapped, "Apple ID password or account rejected. Try again.");
        assert!(!mapped.contains('\n'));
    }

    #[test]
    fn usbmuxd_unreachable_is_the_device_placeholder() {
        let mut app = GuiApp::new();
        let mut snap = snapshot(KeychainSession::None, None);
        snap.usbmuxd_reachable = false;
        app.finish_refresh(Ok(snap));
        assert_eq!(app.device_row_label(), copy::USBMUXD_UNREACHABLE);
    }
}
