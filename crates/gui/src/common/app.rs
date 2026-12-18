//! Shared GUI controller: status, connect, quit, and prompt answering.
//!
//! Shells own widgets and redraw. This module owns the state machine and
//! core calls. It does not import gpui-kit or iced.

use muxdrome_core::{DoctorSnapshot, TwoFactorCallbackResponse};

use super::account::{can_disconnect, CONNECTING, CONNECT_OK, NEED_LOGIN_HINT};
use super::interact::{GuiBridge, Prompt};
use super::status::{log_snapshot, needs_login_banner, status_rows, LOAD_ERROR};

/// Window-visible GUI state shared by every shell.
pub struct GuiApp {
    pub loading: bool,
    pub busy: bool,
    pub snapshot: Option<DoctorSnapshot>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub bridge: GuiBridge,
    pub prompt: Option<Prompt>,
    prompt_key: String,
}

impl Default for GuiApp {
    fn default() -> Self {
        Self {
            loading: false,
            busy: false,
            snapshot: None,
            error: None,
            notice: None,
            bridge: GuiBridge::new(),
            prompt: None,
            prompt_key: String::new(),
        }
    }
}

impl GuiApp {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a status refresh if one is not already running.
    pub fn begin_refresh(&mut self) -> bool {
        if self.loading {
            return false;
        }
        self.loading = true;
        if !self.busy {
            self.error = None;
        }
        true
    }

    pub fn finish_refresh(&mut self, result: Result<DoctorSnapshot, String>) {
        self.loading = false;
        match result {
            Ok(snapshot) => {
                log_snapshot(&snapshot);
                self.snapshot = Some(snapshot);
                if !self.busy {
                    self.error = None;
                }
            }
            Err(detail) => {
                log::error!("gui status failed");
                log::debug!("gui status: {detail}");
                self.error = Some(LOAD_ERROR.into());
            }
        }
    }

    /// Start connect if the window is idle. Returns the bridge for the worker.
    pub fn begin_connect(&mut self) -> Option<GuiBridge> {
        if self.busy {
            return None;
        }
        self.busy = true;
        self.error = None;
        self.notice = Some(CONNECTING.into());
        self.bridge.reset();
        self.prompt = None;
        self.prompt_key.clear();
        Some(self.bridge.clone())
    }

    pub fn finish_connect(&mut self, result: Result<(), String>) {
        self.busy = false;
        self.prompt = None;
        self.prompt_key.clear();
        match result {
            Ok(()) => {
                self.notice = Some(CONNECT_OK.into());
                self.error = None;
            }
            Err(message) => {
                log::error!("{message}");
                self.notice = None;
                self.error = Some(message);
            }
        }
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
            Ok(message) => {
                self.notice = Some(message);
                self.error = None;
            }
            Err(message) => {
                log::error!("{message}");
                self.notice = None;
                self.error = Some(message);
            }
        }
    }

    /// Poll the connect worker.
    pub fn poll_worker(&mut self) -> WorkerPoll {
        if !self.busy {
            return WorkerPoll::default();
        }
        let next = self.bridge.take_prompt();
        let key = next.as_ref().map(prompt_key).unwrap_or_default();
        let mut poll = WorkerPoll::default();
        if key != self.prompt_key {
            self.prompt_key = key;
            self.prompt = next;
            poll.prompt_changed = true;
        }
        if let Some(message) = self.bridge.last_error() {
            if self.error.as_ref() != Some(&message) {
                self.error = Some(message);
                poll.error_changed = true;
            }
        }
        poll
    }

    /// Shells compare this to decide whether widget prefill must run again.
    #[allow(dead_code)] // gpui shell uses this; iced rebuilds drafts from WorkerPoll
    pub fn prompt_key(&self) -> &str {
        &self.prompt_key
    }

    pub fn is_password_prompt(&self) -> bool {
        matches!(self.prompt, Some(Prompt::Password { .. }))
    }

    /// Prefill for Anisette URL or current Apple ID email.
    pub fn prompt_prefill(&self) -> Option<String> {
        match &self.prompt {
            Some(Prompt::Anisette {
                current: Some(url), ..
            }) => Some(url.clone()),
            Some(Prompt::ConnectAccount {
                current: Some(email),
                ..
            }) => Some(email.clone()),
            _ => None,
        }
    }

    pub fn submit_text(&mut self, value: String) {
        self.bridge.submit_text(value);
        self.clear_prompt();
    }

    pub fn pick(&mut self, value: String) {
        self.bridge.submit_text(value);
        self.clear_prompt();
    }

    pub fn cancel_prompt(&mut self) {
        self.bridge.cancel();
        self.clear_prompt();
    }

    pub fn submit_two_factor(&mut self, response: TwoFactorCallbackResponse) {
        self.bridge.submit_two_factor(response);
        self.clear_prompt();
    }

    pub fn can_quit(&self) -> bool {
        self.snapshot.as_ref().map(can_disconnect).unwrap_or(false)
    }

    pub fn config_missing_banner(&self) -> Option<String> {
        self.snapshot
            .as_ref()
            .filter(|snapshot| !snapshot.config_present)
            .map(super::status::config_missing_message)
    }

    pub fn need_login_banner(&self) -> Option<&'static str> {
        self.snapshot
            .as_ref()
            .filter(|snapshot| snapshot.config_present && needs_login_banner(snapshot))
            .map(|_| NEED_LOGIN_HINT)
    }

    pub fn usbmuxd_banner(&self) -> Option<&'static str> {
        self.snapshot
            .as_ref()
            .filter(|snapshot| !snapshot.usbmuxd_reachable)
            .map(|_| muxdrome_core::UNREACHABLE)
    }

    pub fn status_rows(&self) -> Option<[(&'static str, String); 8]> {
        self.snapshot.as_ref().map(status_rows)
    }

    fn clear_prompt(&mut self) {
        self.prompt = None;
        self.prompt_key.clear();
    }
}

/// Result of polling the connect worker.
#[derive(Default)]
pub struct WorkerPoll {
    pub prompt_changed: bool,
    pub error_changed: bool,
}

impl WorkerPoll {
    #[allow(dead_code)] // gpui shell uses this to decide when to redraw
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

    #[test]
    fn begin_connect_is_idempotent_while_busy() {
        let mut app = GuiApp::new();
        assert!(app.begin_connect().is_some());
        assert!(app.begin_connect().is_none());
        app.finish_connect(Ok(()));
        assert!(!app.busy);
        assert_eq!(app.notice.as_deref(), Some(CONNECT_OK));
    }

    #[test]
    fn prompt_prefill_uses_current_email() {
        let mut app = GuiApp::new();
        app.prompt = Some(Prompt::ConnectAccount {
            current: Some("dev@example.com".into()),
            accounts: vec![],
        });
        assert_eq!(app.prompt_prefill().as_deref(), Some("dev@example.com"));
    }
}
