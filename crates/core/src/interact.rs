//! Injectable user interaction for connect / sign / install.
//!
//! CLI implements this with stdin, hidden password input, and stderr prompts.
//! A later GUI implements the same trait with dialogs. Core never reads stdin.

use std::path::Path;

use anyhow::Result;
use isideload::auth::apple_account::{TwoFactorCallbackParams, TwoFactorCallbackResponse};
use isideload::dev::certificates::DevelopmentCertificate;
use rootcause::Report;

/// Front-end callbacks. Methods take `&self` so isideload can hold the value
/// across `Send + Sync` login / max-certs futures.
pub trait Interact: Send + Sync {
    /// One line of user-facing prompt text (CLI: stderr, no extra logging).
    fn say(&self, line: &str);

    /// Write `prompt` then read one trimmed line.
    fn ask(&self, prompt: &str) -> Result<String>;

    /// Hidden Apple ID password. Empty input cancels connect.
    fn prompt_password(&self, email: &str) -> Result<String>;

    /// 2FA code or a resend / SMS / devices command.
    fn two_factor(
        &self,
        params: TwoFactorCallbackParams,
    ) -> Result<TwoFactorCallbackResponse, Report>;

    /// When the development-cert limit is hit: `None` means refuse revoke.
    fn max_certs(&self, certs: Vec<DevelopmentCertificate>) -> Result<Option<Vec<String>>, Report>;

    /// After a successful sign, install was skipped (no / too many USB devices).
    fn warn_install_skipped(&self, reason: &str, kept: &Path);
}
