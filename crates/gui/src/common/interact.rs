//! GUI implementation of [`muxdrome_core::Interact`].
//!
//! Core runs connect on a worker thread and blocks in these methods. The
//! window thread polls [`GuiBridge::take_prompt`], draws a panel, and
//! answers with [`GuiBridge::submit_text`] / [`GuiBridge::submit_two_factor`].
//! Passwords travel only on this channel; they are never logged.

use std::sync::{Arc, Condvar, Mutex};

use anyhow::{anyhow, Result};
use muxdrome_core::{
    normalize_anisette_url, suggested_anisette_urls, two_factor_wait_message,
    DevelopmentCertificate, Interact, Report, TwoFactorCallbackParams, TwoFactorCallbackResponse,
};

use super::account::{CANCELLED, TWO_FACTOR_BAD, TWO_FACTOR_UNKNOWN};
use super::copy;

/// One blocking question the window must answer.
#[derive(Clone)]
pub enum Prompt {
    ConnectAccount {
        current: Option<String>,
    },
    ExistingAccount {
        #[allow(dead_code)]
        current: Option<String>,
        #[allow(dead_code)]
        accounts: Vec<String>,
    },
    Anisette {
        current: Option<String>,
        suggestions: Vec<String>,
    },
    Password {
        email: String,
        retry: bool,
    },
    TwoFactor {
        params: TwoFactorView,
    },
    Text {
        prompt: String,
    },
}

/// 2FA fields safe to show in the window (no secrets).
#[derive(Clone)]
pub struct TwoFactorView {
    pub wait: String,
    pub error: Option<String>,
    pub numbers: Vec<(u32, String)>,
    pub can_resend: bool,
    pub can_send_devices: bool,
}

enum Reply {
    Text(String),
    TwoFactor(TwoFactorCallbackResponse),
    Cancel,
}

struct Slot {
    prompt: Prompt,
    reply: Option<Reply>,
}

struct Inner {
    slot: Mutex<Option<Slot>>,
    cv: Condvar,
    error: Mutex<Option<String>>,
    notes: Mutex<Vec<String>>,
    password_prompts: Mutex<u32>,
}

/// Shared bridge between the connect worker and the window.
#[derive(Clone)]
pub struct GuiBridge {
    inner: Arc<Inner>,
}

impl GuiBridge {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                slot: Mutex::new(None),
                cv: Condvar::new(),
                error: Mutex::new(None),
                notes: Mutex::new(Vec::new()),
                password_prompts: Mutex::new(0),
            }),
        }
    }

    /// Clear leftover prompts / errors before a new connect or quit.
    pub fn reset(&self) {
        *self.inner.slot.lock().expect("gui interact slot") = None;
        *self.inner.error.lock().expect("gui interact error") = None;
        self.inner.notes.lock().expect("gui interact notes").clear();
        *self
            .inner
            .password_prompts
            .lock()
            .expect("gui interact password") = 0;
        self.inner.cv.notify_all();
    }

    /// Pending prompt for the window, if the worker is waiting.
    pub fn take_prompt(&self) -> Option<Prompt> {
        self.inner
            .slot
            .lock()
            .expect("gui interact slot")
            .as_ref()
            .filter(|slot| slot.reply.is_none())
            .map(|slot| slot.prompt.clone())
    }

    pub fn last_error(&self) -> Option<String> {
        self.inner.error.lock().expect("gui interact error").clone()
    }

    pub fn submit_text(&self, value: String) {
        self.answer(Reply::Text(value));
    }

    pub fn submit_two_factor(&self, response: TwoFactorCallbackResponse) {
        self.answer(Reply::TwoFactor(response));
    }

    pub fn cancel(&self) {
        self.answer(Reply::Cancel);
    }

    fn answer(&self, reply: Reply) {
        let mut slot = self.inner.slot.lock().expect("gui interact slot");
        if let Some(pending) = slot.as_mut() {
            pending.reply = Some(reply);
            self.inner.cv.notify_all();
        }
    }

    fn wait_text(&self, prompt: Prompt) -> Result<String> {
        match self.wait(prompt)? {
            Reply::Text(value) => Ok(value),
            Reply::Cancel => Err(anyhow!("{CANCELLED}")),
            Reply::TwoFactor(_) => Err(anyhow!("{CANCELLED}")),
        }
    }

    fn wait(&self, prompt: Prompt) -> Result<Reply> {
        let mut slot = self.inner.slot.lock().expect("gui interact slot");
        *slot = Some(Slot {
            prompt,
            reply: None,
        });
        self.inner.cv.notify_all();
        loop {
            match slot.as_mut() {
                Some(pending) => {
                    if let Some(reply) = pending.reply.take() {
                        *slot = None;
                        return Ok(reply);
                    }
                }
                None => return Ok(Reply::Cancel),
            }
            slot = self.inner.cv.wait(slot).expect("gui interact wait");
        }
    }

    fn two_factor_view(params: &TwoFactorCallbackParams) -> TwoFactorView {
        let error = if params.last_error.is_some() {
            Some(copy::TWO_FACTOR_BAD.into())
        } else if params.unknown {
            Some(copy::TWO_FACTOR_UNKNOWN.into())
        } else {
            None
        };
        TwoFactorView {
            wait: two_factor_wait_message(params),
            error,
            numbers: params
                .numbers
                .iter()
                .map(|number| (number.id, number.number_with_dial_code.clone()))
                .collect(),
            can_resend: !params.unknown,
            can_send_devices: params.sms || params.unknown,
        }
    }
}

impl Interact for GuiBridge {
    fn say(&self, line: &str) {
        self.inner
            .notes
            .lock()
            .expect("gui interact notes")
            .push(line.to_string());
    }

    fn ask(&self, prompt: &str) -> Result<String> {
        self.wait_text(Prompt::Text {
            prompt: prompt.to_string(),
        })
    }

    fn prompt_password(&self, email: &str) -> Result<String> {
        let mut count = self
            .inner
            .password_prompts
            .lock()
            .expect("gui interact password");
        *count += 1;
        let retry = *count > 1;
        drop(count);
        let password = self.wait_text(Prompt::Password {
            email: email.to_string(),
            retry,
        })?;
        if password.is_empty() {
            anyhow::bail!("Apple ID account connect cancelled: empty password");
        }
        Ok(password)
    }

    fn two_factor(
        &self,
        params: TwoFactorCallbackParams,
    ) -> Result<TwoFactorCallbackResponse, Report> {
        if params.last_error.is_some() {
            log::error!("{TWO_FACTOR_BAD}");
            if let Some(detail) = params.last_error.as_deref() {
                log::debug!("2FA rejection detail: {detail}");
            }
        } else if params.unknown {
            log::error!("{TWO_FACTOR_UNKNOWN}");
        } else {
            log::info!("{}", two_factor_wait_message(&params));
        }

        match self.wait(Prompt::TwoFactor {
            params: Self::two_factor_view(&params),
        }) {
            Ok(Reply::TwoFactor(response)) => Ok(response),
            Ok(Reply::Text(code)) => {
                let trimmed = code.trim().to_string();
                if trimmed.is_empty() {
                    Ok(TwoFactorCallbackResponse::Abort)
                } else {
                    Ok(TwoFactorCallbackResponse::SubmitCode(trimmed))
                }
            }
            Ok(Reply::Cancel) | Err(_) => Ok(TwoFactorCallbackResponse::Abort),
        }
    }

    fn max_certs(
        &self,
        _certs: Vec<DevelopmentCertificate>,
    ) -> Result<Option<Vec<String>>, Report> {
        // Iteration 6 asks in the window. Until then, refuse revoke.
        Ok(None)
    }

    fn warn_install_skipped(&self, reason: &str, kept: &std::path::Path) {
        self.say(reason);
        self.say(&format!("signed app kept at {}", kept.display()));
    }

    fn report_error(&self, message: &str) {
        let line = message.lines().next().unwrap_or(message).trim();
        if !line.is_empty() {
            *self.inner.error.lock().expect("gui interact error") = Some(line.to_string());
        }
    }

    fn choose_connect_account(
        &self,
        current: Option<&str>,
        _accounts: &[String],
    ) -> Result<String> {
        let chosen = self.wait_text(Prompt::ConnectAccount {
            current: current.map(str::to_string),
        })?;
        let chosen = chosen.trim().to_string();
        if chosen.is_empty() {
            anyhow::bail!("Apple ID email is empty");
        }
        Ok(chosen)
    }

    fn choose_existing_account(
        &self,
        current: Option<&str>,
        accounts: &[String],
    ) -> Result<String> {
        if let Some(current) = current.filter(|current| {
            accounts
                .iter()
                .any(|account| account.eq_ignore_ascii_case(current))
        }) {
            return Ok(current.to_string());
        }
        if let [account] = accounts {
            return Ok(account.clone());
        }
        let chosen = self.wait_text(Prompt::ExistingAccount {
            current: current.map(str::to_string),
            accounts: accounts.to_vec(),
        })?;
        muxdrome_core::parse_existing_account_choice(&chosen, current, accounts).ok_or_else(|| {
            if chosen.trim().is_empty() {
                anyhow!("no current apple_id; pick a listed number")
            } else {
                anyhow!("unknown account; pick a listed number (new emails need muxdrome connect)")
            }
        })
    }

    fn choose_anisette_url(
        &self,
        configured: Option<&str>,
        suggestions: &[&str],
    ) -> Result<String> {
        let suggestions = if suggestions.is_empty() {
            suggested_anisette_urls()
        } else {
            suggestions
        };
        loop {
            let entered = self.wait_text(Prompt::Anisette {
                current: configured.map(str::to_string),
                suggestions: suggestions.iter().map(|url| (*url).to_string()).collect(),
            })?;
            match normalize_anisette_url(&entered) {
                Ok(url) => return Ok(url),
                Err(err) => self.report_error(&err.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::{Duration, Instant};

    fn wait_for_prompt(bridge: &GuiBridge) -> Prompt {
        let start = Instant::now();
        loop {
            if let Some(prompt) = bridge.take_prompt() {
                return prompt;
            }
            if start.elapsed() > Duration::from_secs(8) {
                panic!("timed out waiting for GUI prompt");
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn password_prompt_roundtrip_does_not_need_apple() {
        let bridge = GuiBridge::new();
        let worker = bridge.clone();
        let handle = thread::spawn(move || worker.prompt_password("dev@example.com"));
        match wait_for_prompt(&bridge) {
            Prompt::Password { email, retry } => {
                assert_eq!(email, "dev@example.com");
                assert!(!retry);
            }
            _ => panic!("expected password prompt"),
        }
        bridge.submit_text("secret-value".into());
        let password = handle.join().unwrap().unwrap();
        assert_eq!(password, "secret-value");
    }

    #[test]
    fn existing_account_prefers_current_without_prompting() {
        let bridge = GuiBridge::new();
        let accounts = vec!["other@example.com".into(), "dev@example.com".into()];

        assert_eq!(
            bridge
                .choose_existing_account(Some("DEV@example.com"), &accounts)
                .unwrap(),
            "DEV@example.com"
        );
        assert!(bridge.take_prompt().is_none());
    }

    #[test]
    fn connect_account_prompt_returns_typed_email() {
        let bridge = GuiBridge::new();
        let worker = bridge.clone();
        let handle = thread::spawn(move || worker.choose_connect_account(None, &[] as &[String]));
        match wait_for_prompt(&bridge) {
            Prompt::ConnectAccount { .. } => {}
            _ => panic!("expected connect account prompt"),
        }
        bridge.submit_text("new@example.com".into());
        assert_eq!(handle.join().unwrap().unwrap(), "new@example.com");
    }

    #[test]
    fn connect_reports_unreachable_anisette_without_apple() {
        let root =
            std::env::temp_dir().join(format!("muxdrome-gui-anisette-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let previous_home = std::env::var_os("MUXDROME_HOME");
        std::env::set_var("MUXDROME_HOME", &root);
        muxdrome_core::init_runtime().ok();

        let bridge = GuiBridge::new();
        let worker = bridge.clone();
        let handle = thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async move {
                let io: std::sync::Arc<dyn Interact> = std::sync::Arc::new(worker);
                muxdrome_core::connect(io).await
            })
        });

        let start = Instant::now();
        loop {
            if handle.is_finished() {
                let result = handle.join().unwrap();
                panic!("connect finished before account prompt: {result:?}");
            }
            if bridge.take_prompt().is_some() {
                break;
            }
            if start.elapsed() > Duration::from_secs(8) {
                panic!("timed out waiting for account prompt");
            }
            thread::sleep(Duration::from_millis(10));
        }
        match bridge.take_prompt() {
            Some(Prompt::ConnectAccount { .. }) => {}
            Some(other) => panic!("expected account prompt, got {}", prompt_name(&other)),
            None => panic!("expected account prompt"),
        }
        bridge.submit_text("nobody@example.com".into());

        match wait_for_prompt(&bridge) {
            Prompt::Anisette { .. } => {}
            other => panic!("expected anisette prompt, got {}", prompt_name(&other)),
        }
        bridge.submit_text("https://127.0.0.1:1".into());

        let start = Instant::now();
        let error = loop {
            if let Some(error) = bridge.last_error() {
                break error;
            }
            if start.elapsed() > Duration::from_secs(12) {
                panic!("timed out waiting for anisette error");
            }
            thread::sleep(Duration::from_millis(20));
        };
        assert!(
            error.contains("anisette")
                || error.contains("unreachable")
                || error.contains("Anisette"),
            "{error}"
        );
        assert!(!error.contains("secret-value"), "{error}");

        bridge.cancel();
        let result = handle.join().unwrap();
        assert!(result.is_err());
        let message = result.unwrap_err().to_string();
        assert!(!message.contains('\n'), "{message}");

        let config = std::fs::read_to_string(root.join("config.toml")).unwrap_or_default();
        assert!(!config.contains("password"), "{config}");
        let _ = std::fs::remove_dir_all(&root);
        match previous_home {
            Some(value) => std::env::set_var("MUXDROME_HOME", value),
            None => std::env::remove_var("MUXDROME_HOME"),
        }
    }

    fn prompt_name(prompt: &Prompt) -> &'static str {
        match prompt {
            Prompt::ConnectAccount { .. } => "ConnectAccount",
            Prompt::ExistingAccount { .. } => "ExistingAccount",
            Prompt::Anisette { .. } => "Anisette",
            Prompt::Password { .. } => "Password",
            Prompt::TwoFactor { .. } => "TwoFactor",
            Prompt::Text { .. } => "Text",
        }
    }
}
