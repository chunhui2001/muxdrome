//! Shared GUI controller: compact window screens, connect, quit, and prompts.
//!
//! Shells own widgets and redraw. This module owns the state machine and
//! core calls. It does not import gpui-kit or iced.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use muxdrome_core::{
    DoctorSnapshot, KeychainSession, ListedDevice, SignStage, TwoFactorCallbackResponse,
};

use super::account::{account_connected, configured_account};
use super::anisette::spawn_suggested_probes;
use super::copy::{self, window_error};
use super::interact::{GuiBridge, Prompt};
use super::status::log_snapshot;
use super::style::{CONTENT_PAD_X, GAP};

pub const WINDOW_WIDTH: f32 = 240.0;
pub const HOME_HEIGHT: f32 = 300.0;
pub const IPA_PREVIEW_HEIGHT: f32 = 313.0;
pub const FORM_HEIGHT: f32 = 340.0;
pub const TALL_HEIGHT: f32 = 400.0;
const DEVICE_SEARCH_INTERVAL: Duration = Duration::from_secs(2);

/// Compact-window screens for iteration 6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Home,
    IpaPreview,
    Doctor,
    Certs,
    About,
    ConfirmDisconnect,
    Login,
    Anisette,
    TwoFactor,
}

impl Screen {
    pub fn height(self, two_factor_methods: bool) -> f32 {
        match self {
            Self::Home | Self::Doctor | Self::Certs | Self::About | Self::ConfirmDisconnect => {
                HOME_HEIGHT
            }
            Self::IpaPreview => IPA_PREVIEW_HEIGHT,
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
    pub signing: bool,
    pub sign_progress: Option<SignStage>,
    sign_progress_rx: Option<Receiver<SignStage>>,
    pub installing: bool,
    pub install_progress: Option<super::install::InstallProgress>,
    install_progress_rx: Option<Receiver<super::install::InstallProgress>>,
    pub install_error: Option<String>,
    /// True after a successful install; the preview shows a success state.
    pub install_success: bool,
    pub snapshot: Option<DoctorSnapshot>,
    pub menu_open: bool,
    pub certs: Vec<muxdrome_core::CertificateInfo>,
    pub certs_loading: bool,
    pub certs_loaded: bool,
    pub certs_error: Option<String>,
    /// Index of the certificate pending revoke confirmation, if any.
    pub revoke_confirm: Option<usize>,
    /// Whether a revoke request is currently in flight.
    pub revoking: bool,
    pub device_dropdown_open: bool,
    pub devices: Vec<ListedDevice>,
    pub selected_device: Option<String>,
    selected_device_details: Option<ListedDevice>,
    pub devices_loading: bool,
    pub device_list_loaded: bool,
    pub device_search_error: Option<String>,
    pub error: Option<String>,
    pub selected_ipa: Option<PathBuf>,
    pub ipa_inspection: Option<muxdrome_core::IpaInspection>,
    pub ipa_loading: bool,
    pub ipa_error: Option<String>,
    pub sign_error: Option<String>,
    pub bridge: GuiBridge,
    pub prompt: Option<Prompt>,
    prompt_key: String,
    pub screen: Screen,
    pub login_email: String,
    pub anisette_draft: String,
    pub anisette_extras: Vec<String>,
    anisette_pending_extra: Option<String>,
    anisette_extra_rx: Option<Receiver<(u64, String, bool)>>,
    anisette_continue_after_add: bool,
    pub two_factor_resent: bool,
    pub two_factor_methods: bool,
    /// Suggested URL probe results. `None` means the probe is still running.
    pub anisette_checks: Vec<(String, Option<bool>)>,
    anisette_probe_id: u64,
    anisette_probe_rx: Option<Receiver<(u64, String, bool)>>,
    anisette_probe_armed: bool,
    pending_email: Option<String>,
    pending_password: Option<String>,
    retry_password: Option<String>,
    anisette_auto_submit: bool,
    user_cancelled: bool,
    last_device_search: Option<Instant>,
}

impl Default for GuiApp {
    fn default() -> Self {
        Self {
            loading: false,
            busy: false,
            signing: false,
            sign_progress: None,
            sign_progress_rx: None,
            installing: false,
            install_progress: None,
            install_progress_rx: None,
            install_error: None,
            install_success: false,
            snapshot: None,
            menu_open: false,
            certs: Vec::new(),
            certs_loading: false,
            certs_loaded: false,
            certs_error: None,
            revoke_confirm: None,
            revoking: false,
            device_dropdown_open: false,
            devices: Vec::new(),
            selected_device: None,
            selected_device_details: None,
            devices_loading: false,
            device_list_loaded: false,
            device_search_error: None,
            error: None,
            selected_ipa: None,
            ipa_inspection: None,
            ipa_loading: false,
            ipa_error: None,
            sign_error: None,
            bridge: GuiBridge::new(),
            prompt: None,
            prompt_key: String::new(),
            screen: Screen::Home,
            login_email: String::new(),
            anisette_draft: String::new(),
            anisette_extras: Vec::new(),
            anisette_pending_extra: None,
            anisette_extra_rx: None,
            anisette_continue_after_add: false,
            two_factor_resent: false,
            two_factor_methods: false,
            anisette_checks: Vec::new(),
            anisette_probe_id: 0,
            anisette_probe_rx: None,
            anisette_probe_armed: false,
            pending_email: None,
            pending_password: None,
            retry_password: None,
            anisette_auto_submit: false,
            user_cancelled: false,
            last_device_search: None,
        }
    }
}

impl GuiApp {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn window_height(&self) -> f32 {
        let height = self.screen.height(self.two_factor_methods);
        if self.screen == Screen::IpaPreview {
            if let Some(error) = self.sign_error.as_deref() {
                height
                    + GAP
                    + super::signing::sign_error_height(error, WINDOW_WIDTH - CONTENT_PAD_X * 2.0)
            } else {
                height
            }
        } else {
            height
        }
    }

    /// True while a connect/sign worker is in flight and not waiting for the user.
    fn menu_blocked(&self) -> bool {
        self.busy && self.prompt.is_none()
    }

    fn wizard_screen_from_prompt(&self) -> Option<Screen> {
        Some(match self.prompt.as_ref()? {
            Prompt::Anisette { .. } => Screen::Anisette,
            Prompt::TwoFactor { .. } => Screen::TwoFactor,
            Prompt::Password { .. }
            | Prompt::ConnectAccount { .. }
            | Prompt::ExistingAccount { .. } => Screen::Login,
            Prompt::Text { .. } => return None,
        })
    }

    pub fn toggle_menu(&mut self) {
        // Overlay only; Logs is a separate window. Doctor/About/Certs stay
        // blocked while a worker is in flight so the wizard screen is not lost.
        self.menu_open = !self.menu_open;
    }

    pub fn close_menu(&mut self) {
        self.menu_open = false;
    }

    pub fn menu_doctor_enabled(&self) -> bool {
        !self.menu_blocked()
    }

    pub fn menu_about_enabled(&self) -> bool {
        !self.menu_blocked()
    }

    pub fn menu_certs_enabled(&self) -> bool {
        !self.busy && !self.certs_loading && !self.revoking
    }

    pub fn open_doctor(&mut self) {
        if self.menu_blocked() {
            return;
        }
        self.menu_open = false;
        self.screen = Screen::Doctor;
    }

    pub fn open_certs(&mut self) -> bool {
        if self.busy || self.certs_loading || self.revoking {
            return false;
        }
        self.menu_open = false;
        self.screen = Screen::Certs;
        self.certs_loaded = false;
        self.certs_error = None;
        true
    }

    pub fn open_about(&mut self) {
        if self.menu_blocked() {
            return;
        }
        self.menu_open = false;
        self.screen = Screen::About;
    }

    pub fn back_from_menu_page(&mut self) {
        if let Some(screen) = self.wizard_screen_from_prompt() {
            self.screen = screen;
            return;
        }
        self.screen = if self.selected_ipa.is_some() {
            Screen::IpaPreview
        } else {
            Screen::Home
        };
    }

    pub fn begin_certs_refresh(&mut self) -> bool {
        if self.certs_loading || self.busy || self.revoking {
            return false;
        }
        self.certs_loading = true;
        self.bridge.reset();
        self.prompt = None;
        self.prompt_key.clear();
        true
    }

    pub fn finish_certs_refresh(
        &mut self,
        result: Result<Vec<muxdrome_core::CertificateInfo>, String>,
    ) {
        self.certs_loading = false;
        self.certs_loaded = true;
        self.prompt = None;
        self.prompt_key.clear();
        self.screen = Screen::Certs;
        if self.user_cancelled {
            self.user_cancelled = false;
            self.certs_error = None;
            return;
        }
        match result {
            Ok(certs) => {
                self.certs = certs;
                self.certs_error = None;
            }
            Err(error) => {
                self.certs.clear();
                self.certs_error = Some(window_error(&error));
            }
        }
    }

    /// Request revoke confirmation for the certificate at `index`.
    pub fn request_revoke(&mut self, index: usize) -> bool {
        if self.busy || self.revoking || self.certs_loading {
            return false;
        }
        if index >= self.certs.len() {
            return false;
        }
        self.revoke_confirm = Some(index);
        true
    }

    pub fn cancel_revoke(&mut self) {
        self.revoke_confirm = None;
    }

    /// Begin the revoke request. Returns the serial number to revoke.
    pub fn begin_revoke(&mut self) -> Option<String> {
        if self.busy || self.revoking || self.certs_loading {
            return None;
        }
        let index = self.revoke_confirm?;
        let cert = self.certs.get(index)?;
        let serial = cert.serial_number.trim().to_string();
        if serial.is_empty() || serial == "-" {
            return None;
        }
        self.revoke_confirm = None;
        self.revoking = true;
        self.bridge.reset();
        self.prompt = None;
        self.prompt_key.clear();
        Some(serial)
    }

    pub fn finish_revoke(&mut self, result: Result<(), String>) {
        self.revoking = false;
        self.prompt = None;
        self.prompt_key.clear();
        self.screen = Screen::Certs;
        if self.user_cancelled {
            self.user_cancelled = false;
            return;
        }
        match result {
            Ok(()) => {
                self.certs_error = None;
                // Refresh the certificate list after a successful revoke.
                self.certs_loaded = false;
            }
            Err(error) => {
                self.certs_error = Some(window_error(&error));
            }
        }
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

    pub fn device_row_label(&self) -> String {
        if let Some(device) = self.selected_device_info() {
            let connection = if self
                .devices
                .iter()
                .any(|listed| self.is_selected_device(&listed.udid))
            {
                device.connection
            } else {
                copy::DEVICE_UNAVAILABLE
            };
            return format!("{} · {connection}", device.name);
        }
        if self.device_search_error.is_some() {
            return copy::USBMUXD_UNREACHABLE.into();
        }
        if self
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| !snapshot.usbmuxd_reachable)
        {
            return copy::USBMUXD_UNREACHABLE.into();
        }
        copy::NO_DEVICE_SELECTED.into()
    }

    pub fn device_row_icon(&self) -> &'static str {
        self.selected_device_info()
            .map(|device| device.kind_icon)
            .unwrap_or(copy::DEVICE_ICON)
    }

    fn selected_device_info(&self) -> Option<&ListedDevice> {
        self.devices
            .iter()
            .find(|device| self.is_selected_device(&device.udid))
            .or_else(|| {
                self.selected_device_details
                    .as_ref()
                    .filter(|device| self.is_selected_device(&device.udid))
            })
    }

    pub fn is_selected_device(&self, udid: &str) -> bool {
        self.selected_device
            .as_deref()
            .is_some_and(|selected| selected.eq_ignore_ascii_case(udid))
    }

    pub fn select_device(&mut self, udid: &str) -> bool {
        if self.busy {
            return false;
        }
        let Some(device) = self
            .devices
            .iter()
            .find(|device| device.udid.eq_ignore_ascii_case(udid))
        else {
            return false;
        };
        self.selected_device = Some(device.udid.clone());
        self.selected_device_details = Some(device.clone());
        self.device_dropdown_open = false;
        self.last_device_search = None;
        true
    }

    pub fn toggle_device_dropdown(&mut self) -> bool {
        if self.busy {
            return false;
        }
        if self.device_dropdown_open {
            self.device_dropdown_open = false;
            self.last_device_search = None;
            return false;
        }
        self.device_dropdown_open = true;
        self.last_device_search = None;
        true
    }

    pub fn begin_device_refresh(&mut self) -> bool {
        let should_refresh = self.device_dropdown_open
            || (self.screen == Screen::Home && self.selected_device.is_some());
        if !should_refresh || self.devices_loading {
            return false;
        }
        let now = Instant::now();
        if self
            .last_device_search
            .is_some_and(|last| now.duration_since(last) < DEVICE_SEARCH_INTERVAL)
        {
            return false;
        }
        self.last_device_search = Some(now);
        self.devices_loading = true;
        true
    }

    pub fn finish_device_refresh(&mut self, result: Result<Vec<ListedDevice>, String>) {
        self.devices_loading = false;
        self.device_list_loaded = true;
        match result {
            Ok(devices) => {
                self.device_search_error = None;
                let devices = unique_devices(devices);
                let selected = self.selected_device.as_ref().and_then(|selected| {
                    devices
                        .iter()
                        .find(|device| device.udid.eq_ignore_ascii_case(selected))
                });
                if let Some(device) = selected {
                    self.selected_device = Some(device.udid.clone());
                    self.selected_device_details = Some(device.clone());
                } else if devices.len() == 1 {
                    self.selected_device = Some(devices[0].udid.clone());
                    self.selected_device_details = Some(devices[0].clone());
                } else {
                    self.selected_device = None;
                    self.selected_device_details = None;
                }
                self.devices = devices;
            }
            Err(error) => {
                self.devices.clear();
                self.device_search_error = Some(error);
            }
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
        self.device_dropdown_open = false;
        self.last_device_search = None;
        self.devices_loading = false;
        self.error = None;
        self.login_email = configured_account().unwrap_or_default();
        self.two_factor_resent = false;
        self.two_factor_methods = false;
        self.screen = Screen::Login;
    }

    pub fn back_from_wizard(&mut self) {
        if self.busy {
            return;
        }
        self.error = None;
        self.retry_password = None;
        self.anisette_auto_submit = false;
        self.screen = Screen::Home;
    }

    /// LOGIN: start core connect and auto-answer account / password prompts.
    pub fn begin_login(&mut self, email: String, password: String) -> Option<GuiBridge> {
        if self.busy || self.certs_loading || self.revoking {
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
        self.retry_password = Some(password.clone());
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
        self.two_factor_resent = false;
        self.two_factor_methods = false;
        if self.user_cancelled {
            self.user_cancelled = false;
            self.retry_password = None;
            self.anisette_auto_submit = false;
            self.error = None;
            self.screen = Screen::Login;
            return;
        }
        match result {
            Ok(()) => {
                self.retry_password = None;
                self.anisette_auto_submit = false;
                self.anisette_extras.clear();
                self.anisette_draft.clear();
                self.error = None;
                self.screen = Screen::Home;
            }
            Err(message) => {
                log::error!("{}", window_error(&message));
                self.error = Some(window_error(&message));
                if message_looks_like_anisette(&message) {
                    self.screen = Screen::Anisette;
                    self.anisette_probe_armed = true;
                } else {
                    self.retry_password = None;
                    self.anisette_auto_submit = false;
                    self.anisette_extras.clear();
                    self.anisette_draft.clear();
                    self.screen = Screen::Login;
                }
            }
        }
    }

    pub fn click_on(&mut self) {
        if self.busy || !self.account_on() {
            return;
        }
        self.device_dropdown_open = false;
        self.last_device_search = None;
        self.devices_loading = false;
        self.error = None;
        self.screen = Screen::ConfirmDisconnect;
    }

    pub fn cancel_disconnect(&mut self) {
        self.screen = if self.selected_ipa.is_some() {
            Screen::IpaPreview
        } else {
            Screen::Home
        };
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
                self.clear_ipa();
                if let Some(snapshot) = &mut self.snapshot {
                    snapshot.session = KeychainSession::Missing;
                }
                self.screen = Screen::Home;
            }
            Err(message) => {
                log::error!("{}", window_error(&message));
                self.error = Some(window_error(&message));
                self.screen = Screen::Home;
            }
        }
    }

    pub fn select_ipa_path(&mut self, path: PathBuf) -> bool {
        if self.busy {
            return false;
        }
        self.sign_error = None;
        let is_ipa = path
            .extension()
            .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("ipa"));
        if !is_ipa {
            self.selected_ipa = None;
            self.ipa_inspection = None;
            self.ipa_loading = false;
            self.ipa_error = Some(copy::ONLY_IPA_FILES.into());
            return false;
        }

        self.selected_ipa = Some(path);
        self.ipa_inspection = None;
        self.ipa_loading = true;
        self.ipa_error = None;
        self.install_success = false;
        self.device_dropdown_open = false;
        self.screen = Screen::IpaPreview;
        true
    }

    pub fn finish_ipa_inspection(
        &mut self,
        path: &Path,
        result: Result<muxdrome_core::IpaInspection, String>,
    ) {
        if self.selected_ipa.as_deref() != Some(path) {
            return;
        }

        self.ipa_loading = false;
        match result {
            Ok(inspection) => {
                self.ipa_inspection = Some(inspection);
                self.ipa_error = None;
            }
            Err(message) => {
                self.ipa_inspection = None;
                self.ipa_error = Some(message);
            }
        }
    }

    pub fn can_sign_ipa(&self) -> bool {
        !self.busy
            && !self.ipa_loading
            && self.account_on()
            && self.selected_ipa.is_some()
            && self
                .ipa_inspection
                .as_ref()
                .is_some_and(|inspection| !inspection.signed)
    }

    /// Install requires a signed package. The button stays visible even when
    /// no device is selected; clicking it then shakes the device row instead.
    pub fn can_install_ipa(&self) -> bool {
        !self.busy
            && !self.ipa_loading
            && self.account_on()
            && self.selected_ipa.is_some()
            && self
                .ipa_inspection
                .as_ref()
                .is_some_and(|inspection| inspection.signed)
    }

    pub fn begin_install(
        &mut self,
        progress_rx: Receiver<super::install::InstallProgress>,
    ) -> InstallRequest {
        if !self.can_install_ipa() {
            return InstallRequest::Unavailable;
        }
        let Some(device) = self.selected_device.clone() else {
            // No device selected: ask the shell to shake the device row.
            return InstallRequest::NeedDevice;
        };
        let Some(path) = self.selected_ipa.clone() else {
            return InstallRequest::Unavailable;
        };
        self.busy = true;
        self.installing = true;
        self.install_progress = None;
        self.install_progress_rx = Some(progress_rx);
        self.error = None;
        self.ipa_error = None;
        self.install_error = None;
        self.install_success = false;
        self.device_dropdown_open = false;
        InstallRequest::Start(path, Some(device))
    }

    /// Dismiss the install success view, returning to the package preview.
    pub fn dismiss_install_success(&mut self) {
        self.install_success = false;
        self.screen = if self.selected_ipa.is_some() {
            Screen::IpaPreview
        } else {
            Screen::Home
        };
    }

    pub fn finish_install(&mut self, result: Result<(), String>) {
        self.busy = false;
        self.installing = false;
        self.install_progress_rx = None;
        self.install_progress = None;
        match result {
            Ok(()) => {
                self.error = None;
                self.install_error = None;
                self.install_success = true;
                self.screen = Screen::IpaPreview;
            }
            Err(message) => {
                let message = copy::window_sign_error(&message);
                log::error!("gui ipa install failed: {}", message);
                self.install_error = Some(message);
                self.install_success = false;
                self.screen = Screen::IpaPreview;
            }
        }
    }

    pub fn begin_sign(
        &mut self,
        progress_rx: Receiver<SignStage>,
    ) -> Option<(PathBuf, Option<String>, GuiBridge)> {
        if !self.can_sign_ipa() {
            return None;
        }
        let path = self.selected_ipa.clone()?;
        let email = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.apple_id.clone())?;
        self.pending_email = Some(email);
        self.pending_password = None;
        self.busy = true;
        self.signing = true;
        self.sign_progress = None;
        self.sign_progress_rx = Some(progress_rx);
        self.user_cancelled = false;
        self.error = None;
        self.ipa_error = None;
        self.sign_error = None;
        self.install_success = false;
        self.device_dropdown_open = false;
        self.bridge.reset();
        self.prompt = None;
        self.prompt_key.clear();
        Some((path, self.selected_device.clone(), self.bridge.clone()))
    }

    pub fn finish_sign(&mut self, result: Result<PathBuf, String>) -> Option<PathBuf> {
        self.busy = false;
        self.signing = false;
        self.sign_progress_rx = None;
        self.sign_progress = None;
        self.prompt = None;
        self.prompt_key.clear();
        self.pending_email = None;
        self.pending_password = None;
        if self.user_cancelled {
            self.user_cancelled = false;
            self.error = None;
            self.screen = Screen::IpaPreview;
            return None;
        }
        match result {
            Ok(path) => {
                self.error = None;
                self.ipa_error = None;
                self.sign_error = None;
                self.selected_ipa = Some(path.clone());
                self.ipa_inspection = None;
                self.ipa_loading = true;
                self.screen = Screen::IpaPreview;
                Some(path)
            }
            Err(message) => {
                let message = copy::window_sign_error(&message);
                log::error!("gui ipa signing failed: {}", message);
                self.sign_error = Some(message);
                self.screen = Screen::IpaPreview;
                None
            }
        }
    }

    pub fn report_ipa_error(&mut self, message: String) {
        self.sign_error = None;
        self.ipa_error = Some(message);
    }

    pub fn clear_ipa(&mut self) {
        if self.busy {
            return;
        }
        self.selected_ipa = None;
        self.ipa_inspection = None;
        self.ipa_loading = false;
        self.ipa_error = None;
        self.sign_error = None;
        self.install_error = None;
        self.install_success = false;
        self.device_dropdown_open = false;
        self.screen = Screen::Home;
    }

    /// Poll the connect worker. Auto-answers account / first password prompts.
    pub fn poll_worker(&mut self) -> WorkerPoll {
        let mut poll = WorkerPoll::default();
        if let Some(rx) = &self.sign_progress_rx {
            while let Ok(stage) = rx.try_recv() {
                if self.sign_progress != Some(stage) {
                    self.sign_progress = Some(stage);
                    poll.progress_changed = true;
                }
            }
        }
        if let Some(rx) = &self.install_progress_rx {
            while let Ok(progress) = rx.try_recv() {
                if self.install_progress != Some(progress) {
                    self.install_progress = Some(progress);
                    poll.progress_changed = true;
                }
            }
        }
        if self.busy || self.certs_loading || self.revoking {
            let next = self.bridge.take_prompt();
            if let Some(prompt) = next.as_ref() {
                if self.try_auto_answer(prompt) {
                    self.prompt = None;
                    self.prompt_key.clear();
                    poll.prompt_changed = true;
                    poll.checks_changed = self.poll_anisette_probes();
                    return poll;
                }
            }
            if self.signing && next.is_none() && self.prompt.is_some() {
                self.clear_prompt();
                self.screen = Screen::IpaPreview;
                poll.prompt_changed = true;
            }
            let key = next.as_ref().map(prompt_key).unwrap_or_default();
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
        }
        poll.checks_changed = self.poll_anisette_probes();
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
            Prompt::Anisette { .. } if self.anisette_auto_submit => {
                self.anisette_auto_submit = false;
                self.bridge.submit_text(self.anisette_extras.join("\n"));
                true
            }
            Prompt::Text { prompt } if self.signing && prompt.contains("Connect now?") => {
                self.bridge.submit_text("y".into());
                true
            }
            _ => false,
        }
    }

    fn apply_prompt_screen(&mut self) {
        let Some(prompt) = self.prompt.as_ref() else {
            return;
        };
        match prompt {
            Prompt::ConnectAccount { current, .. } => {
                if let Some(email) = current {
                    self.login_email = email.clone();
                }
                self.screen = Screen::Login;
            }
            Prompt::Password { email, retry } => {
                self.login_email = email.clone();
                self.screen = Screen::Login;
                if *retry && self.error.is_none() {
                    self.error = Some(window_error(muxdrome_core::PASSWORD_REJECTED));
                }
            }
            Prompt::Anisette { extras, .. } => {
                if self.anisette_extras.is_empty() && !extras.is_empty() {
                    self.anisette_extras = extras.clone();
                }
                self.screen = Screen::Anisette;
                self.anisette_probe_armed = true;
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
        if self.signing {
            self.screen = Screen::IpaPreview;
        }
    }

    pub fn submit_sign_password(&mut self, password: String) -> bool {
        if !self.signing || !matches!(self.prompt, Some(Prompt::Password { retry: false, .. })) {
            return false;
        }
        if password.is_empty() {
            self.error = Some(copy::EMPTY_PASSWORD.into());
            return false;
        }
        self.submit_text(password);
        self.error = None;
        true
    }

    #[allow(dead_code)]
    pub fn pick(&mut self, value: String) {
        self.bridge.submit_text(value);
        self.clear_prompt();
    }

    pub fn add_anisette_extra(&mut self) {
        if self.anisette_pending_extra.is_some() || self.anisette_checking() {
            return;
        }
        if self.anisette_probe_armed {
            self.start_anisette_probes();
        }
        match muxdrome_core::normalize_anisette_url(&self.anisette_draft) {
            Ok(url) => {
                if self.anisette_list_contains(&url) {
                    self.error = Some("Already in the list.".into());
                    self.anisette_continue_after_add = false;
                    return;
                }
                self.error = None;
                self.anisette_pending_extra = Some(url.clone());
                if !self.anisette_checks.iter().any(|(item, _)| item == &url) {
                    self.anisette_checks.push((url.clone(), None));
                }
                self.anisette_extra_rx =
                    Some(spawn_suggested_probes(self.anisette_probe_id, vec![url]));
            }
            Err(err) => {
                self.error = Some(window_error(&err.to_string()));
                self.anisette_continue_after_add = false;
            }
        }
    }

    pub fn remove_anisette_extra(&mut self, url: &str) {
        if self.anisette_checking() || self.anisette_pending_extra.is_some() {
            return;
        }
        self.anisette_extras
            .retain(|item| !item.eq_ignore_ascii_case(url));
        self.anisette_checks
            .retain(|(item, _)| !item.eq_ignore_ascii_case(url));
    }

    pub fn anisette_adding(&self) -> bool {
        self.anisette_pending_extra.is_some()
    }

    fn anisette_list_contains(&self, url: &str) -> bool {
        let key = url.trim().trim_end_matches('/');
        self.anisette_extras
            .iter()
            .any(|item| item.trim_end_matches('/').eq_ignore_ascii_case(key))
            || self
                .suggested_anisette_urls()
                .iter()
                .any(|item| item.trim_end_matches('/').eq_ignore_ascii_case(key))
    }

    fn finish_anisette_submit(&mut self) {
        let extras = self.anisette_extras.join("\n");
        self.submit_text(extras);
    }

    /// Continue on the Anisette page. Returns a new connect bridge when retrying
    /// after a failed connect (the worker prompt is already gone).
    pub fn submit_anisette(&mut self) -> Option<GuiBridge> {
        if self.anisette_checking() || self.anisette_pending_extra.is_some() {
            return None;
        }
        if matches!(self.prompt, Some(Prompt::Anisette { .. })) {
            if !self.anisette_draft.trim().is_empty() {
                self.anisette_continue_after_add = true;
                self.add_anisette_extra();
                if self.anisette_pending_extra.is_none() {
                    self.anisette_continue_after_add = false;
                }
                return None;
            }
            self.finish_anisette_submit();
            return None;
        }
        self.retry_connect_from_anisette()
    }

    fn retry_connect_from_anisette(&mut self) -> Option<GuiBridge> {
        if self.busy || self.screen != Screen::Anisette {
            return None;
        }
        let password = self.retry_password.clone()?;
        let email = self.login_email.clone();
        self.anisette_auto_submit = true;
        let bridge = self.begin_login(email, password)?;
        self.screen = Screen::Anisette;
        Some(bridge)
    }

    pub fn should_keep_login_password(&self) -> bool {
        self.retry_password.is_some()
    }

    /// Login request is in flight. A password retry prompt is waiting for input.
    pub fn login_connecting(&self) -> bool {
        self.busy
            && self.screen == Screen::Login
            && !(self.signing && matches!(self.prompt, Some(Prompt::Password { .. })))
            && !matches!(self.prompt, Some(Prompt::Password { retry: true, .. }))
    }

    pub fn waiting_password_retry(&self) -> bool {
        matches!(self.prompt, Some(Prompt::Password { retry: true, .. }))
    }

    /// Answer the password prompt that follows a rejected password.
    pub fn submit_password_retry(&mut self, password: String) -> bool {
        if !self.waiting_password_retry() {
            return false;
        }
        if password.is_empty() {
            self.error = Some(copy::EMPTY_PASSWORD.into());
            return false;
        }
        self.error = None;
        self.bridge.submit_text(password);
        self.clear_prompt();
        if self.signing {
            self.screen = Screen::IpaPreview;
        }
        true
    }

    /// Continue was pressed and the worker is still probing the URL.
    pub fn anisette_checking(&self) -> bool {
        self.screen == Screen::Anisette && self.busy && self.prompt.is_none()
    }

    /// `Some(true)` passed, `Some(false)` failed, `None` still probing or unknown.
    pub fn anisette_check(&self, url: &str) -> Option<bool> {
        self.anisette_checks
            .iter()
            .find(|(item, _)| item == url)
            .and_then(|(_, result)| *result)
    }

    /// Suggested URL probes are still running, or the page has not started them yet.
    #[allow(dead_code)]
    pub fn anisette_probes_pending(&self) -> bool {
        self.screen == Screen::Anisette
            && (self.anisette_probe_armed
                || self.anisette_checks.is_empty()
                || self
                    .anisette_checks
                    .iter()
                    .any(|(_, result)| result.is_none()))
    }

    fn poll_anisette_probes(&mut self) -> bool {
        if self.screen != Screen::Anisette {
            self.anisette_probe_armed = false;
            self.anisette_probe_rx = None;
            self.anisette_extra_rx = None;
            self.anisette_pending_extra = None;
            self.anisette_continue_after_add = false;
            return false;
        }
        if self.anisette_probe_armed && !self.anisette_checking() {
            self.start_anisette_probes();
        }
        self.drain_anisette_probes()
    }

    fn start_anisette_probes(&mut self) {
        self.anisette_probe_armed = false;
        self.anisette_probe_id = self.anisette_probe_id.wrapping_add(1);
        let mut urls = self.anisette_extras.clone();
        if let Some(pending) = &self.anisette_pending_extra {
            if !urls.iter().any(|item| item.eq_ignore_ascii_case(pending)) {
                urls.push(pending.clone());
            }
        }
        urls.extend(self.suggested_anisette_urls());
        self.anisette_checks = urls.iter().cloned().map(|url| (url, None)).collect();
        self.anisette_probe_rx = Some(spawn_suggested_probes(self.anisette_probe_id, urls));
    }

    fn suggested_anisette_urls(&self) -> Vec<String> {
        match &self.prompt {
            Some(Prompt::Anisette { suggestions, .. }) if !suggestions.is_empty() => {
                suggestions.clone()
            }
            _ => muxdrome_core::suggested_anisette_urls()
                .iter()
                .map(|url| (*url).to_string())
                .collect(),
        }
    }

    fn drain_anisette_probes(&mut self) -> bool {
        let mut incoming = Vec::new();
        incoming.extend(drain_probe_rx(&mut self.anisette_probe_rx));
        incoming.extend(drain_probe_rx(&mut self.anisette_extra_rx));
        let mut changed = false;
        for (id, url, ok) in incoming {
            changed |= self.apply_anisette_probe(id, url, ok);
        }
        changed
    }

    fn apply_anisette_probe(&mut self, id: u64, url: String, ok: bool) -> bool {
        if id != self.anisette_probe_id {
            return false;
        }
        {
            let Some(slot) = self
                .anisette_checks
                .iter_mut()
                .find(|(item, _)| item == &url)
            else {
                return false;
            };
            if slot.1 == Some(ok) {
                return false;
            }
            slot.1 = Some(ok);
        }
        if self.anisette_pending_extra.as_deref() == Some(url.as_str()) {
            self.anisette_pending_extra = None;
            if ok {
                if !self.anisette_extras.iter().any(|item| item == &url) {
                    self.anisette_extras.push(url);
                }
                self.anisette_draft.clear();
                if self.anisette_continue_after_add {
                    self.anisette_continue_after_add = false;
                    self.finish_anisette_submit();
                }
            } else {
                self.anisette_continue_after_add = false;
                self.error = Some(window_error(muxdrome_core::ANISETTE_UNAVAILABLE));
            }
        }
        true
    }

    pub fn cancel_connect(&mut self) {
        if self.certs_loading || self.revoking {
            self.user_cancelled = true;
            self.bridge.cancel();
            self.clear_prompt();
            return;
        }
        if !self.busy {
            self.back_from_wizard();
            return;
        }
        self.user_cancelled = true;
        self.bridge.cancel();
        self.clear_prompt();
        if self.signing {
            self.screen = Screen::IpaPreview;
        }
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
        if self.signing {
            self.screen = Screen::IpaPreview;
        }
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
    lower.contains("anisette") || message == muxdrome_core::GSA_UNAVAILABLE
}

/// Result of requesting an install from the shell.
#[derive(Debug, Clone, PartialEq)]
pub enum InstallRequest {
    /// Start installing the package to the given device UDID.
    Start(PathBuf, Option<String>),
    /// No device is selected; the shell should shake the device row.
    NeedDevice,
    /// Install cannot be started right now.
    Unavailable,
}

/// Result of polling the connect worker.
#[derive(Default)]
pub struct WorkerPoll {
    pub prompt_changed: bool,
    pub error_changed: bool,
    pub checks_changed: bool,
    pub progress_changed: bool,
}

impl WorkerPoll {
    #[allow(dead_code)]
    pub fn any(&self) -> bool {
        self.prompt_changed || self.error_changed || self.checks_changed || self.progress_changed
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

fn drain_probe_rx(rx: &mut Option<Receiver<(u64, String, bool)>>) -> Vec<(u64, String, bool)> {
    let mut incoming = Vec::new();
    let mut disconnected = false;
    if let Some(channel) = rx.as_ref() {
        loop {
            match channel.try_recv() {
                Ok(item) => incoming.push(item),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
    }
    if disconnected {
        *rx = None;
    }
    incoming
}

fn unique_devices(devices: Vec<ListedDevice>) -> Vec<ListedDevice> {
    let mut unique: Vec<ListedDevice> = Vec::new();
    for device in devices {
        if let Some(existing) = unique
            .iter_mut()
            .find(|existing| existing.udid.eq_ignore_ascii_case(&device.udid))
        {
            if device.connection == "USB" && existing.connection != "USB" {
                *existing = device;
            }
        } else {
            unique.push(device);
        }
    }
    unique
}

#[cfg(test)]
mod tests {
    use super::*;
    use muxdrome_core::{Interact, KeychainSession};
    use std::time::{Duration, Instant};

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

    fn listed_device(udid: &str, connection: &'static str) -> ListedDevice {
        ListedDevice {
            kind_icon: "iPad",
            name: "Test iPad".into(),
            model: "iPad (A16)".into(),
            udid: udid.into(),
            connection,
            device_id: 1,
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
        assert_eq!(app.device_row_label(), copy::NO_DEVICE_SELECTED);
    }

    #[test]
    fn ipa_selection_accepts_case_insensitive_extension() {
        let mut app = GuiApp::new();
        let path = PathBuf::from("/tmp/package.IPA");

        assert!(app.select_ipa_path(path.clone()));
        assert_eq!(app.selected_ipa.as_ref(), Some(&path));
        assert_eq!(app.screen, Screen::IpaPreview);
        assert!(app.ipa_loading);
        assert_eq!(app.ipa_error, None);
    }

    #[test]
    fn stale_ipa_inspection_does_not_replace_new_selection() {
        let mut app = GuiApp::new();
        let first = PathBuf::from("/tmp/first.ipa");
        let second = PathBuf::from("/tmp/second.ipa");
        app.select_ipa_path(first.clone());
        app.select_ipa_path(second.clone());

        app.finish_ipa_inspection(
            &first,
            Ok(muxdrome_core::IpaInspection {
                size_bytes: 10,
                signed: false,
            }),
        );
        assert!(app.ipa_loading);
        assert_eq!(app.selected_ipa.as_ref(), Some(&second));

        app.finish_ipa_inspection(
            &second,
            Ok(muxdrome_core::IpaInspection {
                size_bytes: 20,
                signed: true,
            }),
        );
        assert!(!app.ipa_loading);
        assert_eq!(
            app.ipa_inspection,
            Some(muxdrome_core::IpaInspection {
                size_bytes: 20,
                signed: true,
            })
        );
    }

    #[test]
    fn signing_uses_selected_device_and_replaces_ipa_on_success() {
        let mut app = GuiApp::new();
        app.snapshot = Some(snapshot(KeychainSession::Present, Some("dev@example.com")));
        let source = PathBuf::from("/tmp/package.ipa");
        app.selected_ipa = Some(source.clone());
        app.ipa_inspection = Some(muxdrome_core::IpaInspection {
            size_bytes: 10,
            signed: false,
        });
        app.selected_device = Some("device-udid".into());

        let (progress_tx, progress_rx) = std::sync::mpsc::channel();
        let (path, udid, _) = app.begin_sign(progress_rx).expect("sign should start");
        assert_eq!(path, source);
        assert_eq!(udid.as_deref(), Some("device-udid"));
        assert!(app.busy);
        assert!(app.signing);
        assert_eq!(app.sign_error, None);

        progress_tx.send(SignStage::Codesign).unwrap();
        assert!(app.poll_worker().progress_changed);
        assert_eq!(app.sign_progress, Some(SignStage::Codesign));

        let signed = PathBuf::from("/tmp/package-signed.ipa");
        assert_eq!(app.finish_sign(Ok(signed.clone())), Some(signed));
        assert!(!app.busy);
        assert!(!app.signing);
        assert!(app.ipa_loading);
        assert_eq!(app.sign_error, None);
        assert!(!app.can_sign_ipa());
    }

    #[test]
    fn signing_failure_is_separate_from_ipa_inspection_errors() {
        let mut app = GuiApp::new();
        app.snapshot = Some(snapshot(KeychainSession::Present, Some("dev@example.com")));
        app.selected_ipa = Some(PathBuf::from("/tmp/package.ipa"));
        app.ipa_inspection = Some(muxdrome_core::IpaInspection {
            size_bytes: 10,
            signed: false,
        });
        app.begin_sign(std::sync::mpsc::channel().1)
            .expect("sign should start");

        assert_eq!(app.sign_error, None);
        assert_eq!(app.ipa_error, None);

        app.finish_sign(Err("Signing failed\ninternal details".into()));

        assert_eq!(
            app.sign_error.as_deref(),
            Some("Signing failed\ninternal details")
        );
        assert_eq!(app.ipa_error, None);

        assert!(app.select_ipa_path(PathBuf::from("/tmp/next.ipa")));
        assert_eq!(app.sign_error, None);
    }

    #[test]
    fn signing_password_prompt_returns_to_preview_after_submission() {
        let mut app = GuiApp::new();
        app.snapshot = Some(snapshot(KeychainSession::Present, Some("dev@example.com")));
        app.selected_ipa = Some(PathBuf::from("/tmp/package.ipa"));
        app.ipa_inspection = Some(muxdrome_core::IpaInspection {
            size_bytes: 10,
            signed: false,
        });
        let (_, _, bridge) = app
            .begin_sign(std::sync::mpsc::channel().1)
            .expect("sign should start");
        let worker = bridge.clone();
        let handle = std::thread::spawn(move || worker.prompt_password("dev@example.com").unwrap());

        let start = Instant::now();
        loop {
            app.poll_worker();
            if matches!(app.prompt, Some(Prompt::Password { retry: false, .. })) {
                break;
            }
            if start.elapsed() > Duration::from_secs(2) {
                panic!("sign password prompt did not reach the window");
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        assert!(!app.login_connecting());
        assert!(app.submit_sign_password("secret".into()));
        assert_eq!(app.screen, Screen::IpaPreview);
        assert_eq!(handle.join().unwrap(), "secret");
    }

    #[test]
    fn sign_button_requires_connected_account_and_unsigned_inspection() {
        let mut app = GuiApp::new();
        app.selected_ipa = Some(PathBuf::from("/tmp/package.ipa"));
        app.ipa_inspection = Some(muxdrome_core::IpaInspection {
            size_bytes: 10,
            signed: false,
        });
        assert!(!app.can_sign_ipa());

        app.snapshot = Some(snapshot(KeychainSession::Present, Some("dev@example.com")));
        assert!(app.can_sign_ipa());
        app.busy = true;
        assert!(!app.can_sign_ipa());
        app.busy = false;
        app.ipa_inspection.as_mut().unwrap().signed = true;
        assert!(!app.can_sign_ipa());
    }

    #[test]
    fn clearing_ipa_returns_to_home_and_resets_inspection() {
        let mut app = GuiApp::new();
        let path = PathBuf::from("/tmp/package.ipa");
        app.select_ipa_path(path.clone());
        app.finish_ipa_inspection(
            &path,
            Ok(muxdrome_core::IpaInspection {
                size_bytes: 10,
                signed: false,
            }),
        );

        app.clear_ipa();

        assert_eq!(app.screen, Screen::Home);
        assert_eq!(app.selected_ipa, None);
        assert_eq!(app.ipa_inspection, None);
        assert!(!app.ipa_loading);
    }

    #[test]
    fn ipa_selection_rejects_other_extensions() {
        let mut app = GuiApp::new();

        assert!(!app.select_ipa_path(PathBuf::from("/tmp/package.zip")));
        assert_eq!(app.selected_ipa, None);
        assert_eq!(app.ipa_error.as_deref(), Some(copy::ONLY_IPA_FILES));
    }

    #[test]
    fn opening_connect_goes_straight_to_login() {
        let mut app = GuiApp::new();
        app.open_connect_wizard();
        assert_eq!(app.screen, Screen::Login);
    }

    #[test]
    fn empty_device_dropdown_can_open_and_close() {
        let mut app = GuiApp::new();
        assert!(app.toggle_device_dropdown());
        assert!(app.device_dropdown_open);
        assert!(app.begin_device_refresh());
        assert!(!app.begin_device_refresh());
        assert!(!app.toggle_device_dropdown());
        assert!(!app.device_dropdown_open);
    }

    #[test]
    fn device_dropdown_stays_open_when_a_device_is_found() {
        let mut app = GuiApp::new();
        assert!(app.toggle_device_dropdown());
        assert!(app.begin_device_refresh());
        app.finish_device_refresh(Ok(vec![listed_device("abc", "network")]));
        assert!(app.device_dropdown_open);
        assert_eq!(app.device_row_label(), "Test iPad · network");
    }

    #[test]
    fn device_refresh_merges_duplicate_links_and_prefers_usb() {
        let mut app = GuiApp::new();
        assert!(app.toggle_device_dropdown());
        assert!(app.begin_device_refresh());
        app.finish_device_refresh(Ok(vec![
            listed_device("ABC", "network"),
            listed_device("abc", "USB"),
        ]));
        assert_eq!(app.devices.len(), 1);
        assert_eq!(app.device_row_label(), "Test iPad · USB");
        assert_eq!(app.device_row_icon(), "iPad");
    }

    #[test]
    fn selected_usb_switches_to_network_link_after_disconnect() {
        let mut app = GuiApp::new();
        assert!(app.toggle_device_dropdown());
        assert!(app.begin_device_refresh());
        app.finish_device_refresh(Ok(vec![
            listed_device("ABC", "USB"),
            listed_device("other", "network"),
        ]));

        assert!(app.select_device("ABC"));
        assert!(app.begin_device_refresh());
        app.finish_device_refresh(Ok(vec![
            listed_device("abc", "network"),
            listed_device("other", "network"),
        ]));

        assert_eq!(app.selected_device.as_deref(), Some("abc"));
        assert_eq!(app.device_row_label(), "Test iPad · network");
    }

    #[test]
    fn selected_device_survives_temporary_refresh_failure() {
        let mut app = GuiApp::new();
        app.toggle_device_dropdown();
        app.finish_device_refresh(Ok(vec![listed_device("ABC", "USB")]));
        assert!(app.select_device("ABC"));

        app.finish_device_refresh(Err("temporary device lookup failure".into()));

        assert_eq!(app.selected_device.as_deref(), Some("ABC"));
        assert_eq!(
            app.device_row_label(),
            format!("Test iPad · {}", copy::DEVICE_UNAVAILABLE)
        );

        app.finish_device_refresh(Ok(vec![listed_device("abc", "network")]));
        assert_eq!(app.device_row_label(), "Test iPad · network");
        assert!(app.is_selected_device("ABC"));
    }

    #[test]
    fn disconnected_selected_device_is_cleared_after_successful_refresh() {
        let mut app = GuiApp::new();
        assert!(app.toggle_device_dropdown());
        app.finish_device_refresh(Ok(vec![listed_device("ABC", "USB")]));
        assert!(app.select_device("ABC"));

        app.finish_device_refresh(Ok(vec![]));

        assert_eq!(app.selected_device, None);
        assert_eq!(app.device_row_label(), copy::NO_DEVICE_SELECTED);
    }

    #[test]
    fn device_search_error_survives_until_a_refresh_succeeds() {
        let mut app = GuiApp::new();
        assert!(app.toggle_device_dropdown());
        app.finish_device_refresh(Err("usbmuxd unreachable".into()));
        assert!(app.device_search_error.is_some());

        assert!(app.begin_device_refresh());
        assert!(
            app.device_search_error.is_some(),
            "starting a refresh must not clear the visible error"
        );

        app.finish_device_refresh(Ok(vec![]));
        assert!(app.device_search_error.is_none());
    }

    #[test]
    fn multiple_devices_require_an_explicit_selection() {
        let mut app = GuiApp::new();
        assert!(app.toggle_device_dropdown());
        assert!(app.begin_device_refresh());
        app.finish_device_refresh(Ok(vec![
            listed_device("one", "USB"),
            listed_device("two", "network"),
        ]));
        assert_eq!(app.selected_device, None);
        assert_eq!(app.device_row_label(), copy::NO_DEVICE_SELECTED);
        assert!(app.select_device("two"));
        assert_eq!(app.selected_device.as_deref(), Some("two"));
        assert!(!app.device_dropdown_open);
        assert_eq!(app.screen, Screen::Home);
    }

    #[test]
    fn open_device_dropdown_rechecks_at_a_limited_interval() {
        let mut app = GuiApp::new();
        app.device_dropdown_open = true;
        app.last_device_search = Some(Instant::now() - Duration::from_secs(3));
        assert!(app.begin_device_refresh());
        app.finish_device_refresh(Ok(Vec::new()));
        assert!(!app.begin_device_refresh());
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
    fn clicking_connected_account_opens_disconnect_confirmation() {
        let mut app = GuiApp::new();
        app.finish_refresh(Ok(snapshot(
            KeychainSession::Present,
            Some("dev@example.com"),
        )));

        app.click_on();

        assert_eq!(app.screen, Screen::ConfirmDisconnect);
    }

    #[test]
    fn hamburger_toggles_the_menu() {
        let mut app = GuiApp::new();

        app.toggle_menu();
        assert!(app.menu_open);

        app.toggle_menu();
        assert!(!app.menu_open);

        app.toggle_menu();
        assert!(app.menu_open);
        app.close_menu();
        assert!(!app.menu_open);
        app.close_menu();
        assert!(!app.menu_open);
    }

    fn anisette_prompt() -> Prompt {
        Prompt::Anisette {
            current: None,
            suggestions: Vec::new(),
            extras: Vec::new(),
        }
    }

    #[test]
    fn hamburger_opens_while_anisette_prompt_is_waiting() {
        let mut app = GuiApp::new();
        app.busy = true;
        app.screen = Screen::Anisette;
        app.prompt = Some(anisette_prompt());
        app.toggle_menu();
        assert!(app.menu_open);
        app.open_doctor();
        assert_eq!(app.screen, Screen::Doctor);
        app.back_from_menu_page();
        assert_eq!(app.screen, Screen::Anisette);
        assert!(!app.open_certs());
        assert!(app.menu_doctor_enabled());
        assert!(app.menu_about_enabled());
        assert!(!app.menu_certs_enabled());
    }

    #[test]
    fn hamburger_opens_while_connect_is_in_flight() {
        let mut app = GuiApp::new();
        app.busy = true;
        app.screen = Screen::Anisette;
        app.toggle_menu();
        assert!(app.menu_open);
        app.open_doctor();
        assert_eq!(app.screen, Screen::Anisette);
        app.open_about();
        assert_eq!(app.screen, Screen::Anisette);
        assert!(!app.open_certs());
        assert_eq!(app.screen, Screen::Anisette);
        assert!(app.menu_open);
        assert!(!app.menu_doctor_enabled());
        assert!(!app.menu_about_enabled());
        assert!(!app.menu_certs_enabled());
    }

    #[test]
    fn open_doctor_from_menu() {
        let mut app = GuiApp::new();

        app.toggle_menu();
        assert!(app.menu_open);

        app.open_doctor();
        assert!(!app.menu_open);
        assert_eq!(app.screen, Screen::Doctor);
    }

    #[test]
    fn open_certs_from_menu() {
        let mut app = GuiApp::new();

        app.toggle_menu();
        assert!(app.menu_open);

        assert!(app.open_certs());
        assert!(!app.menu_open);
        assert_eq!(app.screen, Screen::Certs);
    }

    #[test]
    fn finish_certs_refresh_returns_to_certs_from_two_factor() {
        let mut app = GuiApp::new();
        app.screen = Screen::TwoFactor;
        app.certs_loading = true;
        app.finish_certs_refresh(Err(
            "login failed: verification code failed; run muxdrome connect again".into(),
        ));
        assert_eq!(app.screen, Screen::Certs);
        assert!(!app.certs_loading);
        assert_eq!(
            app.certs_error.as_deref(),
            Some("login failed: verification code failed. Try again.")
        );
    }

    #[test]
    fn begin_login_is_blocked_while_certs_load() {
        let mut app = GuiApp::new();
        app.certs_loading = true;
        assert!(app
            .begin_login("dev@example.com".into(), "secret".into())
            .is_none());
    }

    #[test]
    fn finish_revoke_returns_to_certs_from_two_factor() {
        let mut app = GuiApp::new();
        app.screen = Screen::TwoFactor;
        app.revoking = true;
        app.certs_loaded = true;
        app.finish_revoke(Err(
            "login failed: verification code failed; run muxdrome connect again".into(),
        ));
        assert_eq!(app.screen, Screen::Certs);
        assert!(!app.revoking);
        assert!(app.certs_loaded);
        assert_eq!(
            app.certs_error.as_deref(),
            Some("login failed: verification code failed. Try again.")
        );
    }

    #[test]
    fn cancel_connect_aborts_certs_two_factor() {
        let mut app = GuiApp::new();
        app.certs_loading = true;
        app.screen = Screen::TwoFactor;
        app.cancel_connect();
        assert!(app.user_cancelled);
        assert_eq!(app.screen, Screen::TwoFactor);
        app.finish_certs_refresh(Err("cancelled".into()));
        assert_eq!(app.screen, Screen::Certs);
        assert!(!app.certs_loading);
        assert!(app.certs_error.is_none());
    }

    #[test]
    fn open_about_from_menu() {
        let mut app = GuiApp::new();

        app.toggle_menu();
        app.open_about();

        assert!(!app.menu_open);
        assert_eq!(app.screen, Screen::About);

        app.back_from_menu_page();
        assert_eq!(app.screen, Screen::Home);
    }

    #[test]
    fn toggling_menu_does_not_leave_doctor_or_certs_page() {
        let mut app = GuiApp::new();

        app.open_doctor();
        assert_eq!(app.screen, Screen::Doctor);

        app.toggle_menu();
        assert!(app.menu_open);
        assert_eq!(
            app.screen,
            Screen::Doctor,
            "menu overlay should not change screen"
        );

        app.toggle_menu();
        assert!(!app.menu_open);
        assert_eq!(
            app.screen,
            Screen::Doctor,
            "closing menu should not leave doctor page"
        );

        app.open_certs();
        assert_eq!(app.screen, Screen::Certs);

        app.toggle_menu();
        assert!(app.menu_open);
        assert_eq!(
            app.screen,
            Screen::Certs,
            "menu overlay should not change screen"
        );

        app.toggle_menu();
        assert!(!app.menu_open);
        assert_eq!(
            app.screen,
            Screen::Certs,
            "closing menu should not leave certs page"
        );
    }

    #[test]
    fn successful_disconnect_turns_account_off() {
        let mut app = GuiApp::new();
        app.finish_refresh(Ok(snapshot(
            KeychainSession::Unknown,
            Some("dev@example.com"),
        )));
        assert!(app.account_on());

        assert!(app.begin_disconnect());
        app.finish_disconnect(Ok("Disconnected".into()));

        assert!(!app.account_on());
        assert_eq!(app.account_footer(), copy::NOT_CONNECTED);
    }

    #[test]
    fn password_retry_prompt_returns_the_login_form() {
        let mut app = GuiApp::new();
        let bridge = app
            .begin_login("dev@example.com".into(), "wrong-password".into())
            .expect("login starts");
        let worker = bridge.clone();
        let handle = std::thread::spawn(move || {
            let first = worker.prompt_password("dev@example.com").unwrap();
            assert_eq!(first, "wrong-password");
            worker.report_error("Apple ID password or account rejected");
            worker.prompt_password("dev@example.com").unwrap()
        });
        let start = Instant::now();
        loop {
            app.poll_worker();
            if app.waiting_password_retry() {
                break;
            }
            if start.elapsed() > Duration::from_secs(2) {
                panic!("password retry prompt did not reach the window");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(app.screen, Screen::Login);
        assert!(!app.login_connecting());
        assert!(app.submit_password_retry("second-password".into()));
        assert!(app.login_connecting());
        assert_eq!(handle.join().unwrap(), "second-password");
    }

    #[test]
    fn password_retry_leaves_the_connecting_state() {
        let mut app = GuiApp::new();
        app.busy = true;
        app.screen = Screen::Login;
        assert!(app.login_connecting());
        app.prompt = Some(Prompt::Password {
            email: "dev@example.com".into(),
            retry: true,
        });
        assert!(!app.login_connecting());
        assert!(app.waiting_password_retry());
        assert!(!app.submit_password_retry(String::new()));
        assert_eq!(app.error.as_deref(), Some(copy::EMPTY_PASSWORD));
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
        assert_eq!(Screen::IpaPreview.height(false), 313.0);
        assert_eq!(Screen::Doctor.height(false), 300.0);
        assert_eq!(Screen::Certs.height(false), 300.0);
        assert_eq!(Screen::About.height(false), 300.0);
        assert_eq!(Screen::ConfirmDisconnect.height(false), 300.0);
        assert_eq!(Screen::Login.height(false), 340.0);
        assert_eq!(Screen::TwoFactor.height(false), 340.0);
        assert_eq!(Screen::TwoFactor.height(true), 400.0);
        assert_eq!(Screen::Anisette.height(false), 400.0);
    }

    #[test]
    fn sign_error_height_tracks_wrapping_and_disappears_when_cleared() {
        let mut app = GuiApp::new();
        app.screen = Screen::IpaPreview;
        let base_height = Screen::IpaPreview.height(false);
        assert_eq!(app.window_height(), base_height);
        app.sign_error = Some("certificate limit reached".into());
        let short_height = app.window_height();
        assert!(short_height > base_height);
        app.sign_error = Some("certificate limit reached ".repeat(20));
        assert!(app.window_height() > short_height);
        app.sign_error = None;
        assert_eq!(app.window_height(), base_height);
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
    fn anisette_suggested_checks_keep_the_latest_probe() {
        let mut app = GuiApp::new();
        app.screen = Screen::Anisette;
        app.anisette_probe_id = 2;
        app.anisette_checks = vec![("https://ani.iloader.app".into(), None)];
        app.apply_anisette_probe(1, "https://ani.iloader.app".into(), true);
        assert_eq!(app.anisette_check("https://ani.iloader.app"), None);
        app.apply_anisette_probe(2, "https://ani.iloader.app".into(), false);
        assert_eq!(app.anisette_check("https://ani.iloader.app"), Some(false));
    }

    #[test]
    fn anisette_continue_waits_for_the_probe() {
        let mut app = GuiApp::new();
        app.busy = true;
        app.screen = Screen::Anisette;
        app.prompt = Some(Prompt::Anisette {
            current: None,
            suggestions: Vec::new(),
            extras: Vec::new(),
        });
        assert!(!app.anisette_checking());
        app.submit_anisette();
        assert!(app.anisette_checking());
        app.submit_anisette();
        assert!(app.anisette_checking());
    }

    #[test]
    fn continue_after_anisette_failure_restarts_connect() {
        let mut app = GuiApp::new();
        assert!(app
            .begin_login("dev@example.com".into(), "secret".into())
            .is_some());
        app.finish_connect(Err(
            "Could not connect using any Anisette server:\n  - https://ani.iloader.app".into(),
        ));
        assert_eq!(app.screen, Screen::Anisette);
        assert!(!app.busy);
        assert!(app.should_keep_login_password());
        let retry = app.submit_anisette();
        assert!(retry.is_some());
        assert!(app.busy);
        assert_eq!(app.screen, Screen::Anisette);
        assert!(app.anisette_checking());
    }

    #[test]
    fn gsa_unavailable_keeps_anisette_screen() {
        let mut app = GuiApp::new();
        assert!(app
            .begin_login("dev@example.com".into(), "secret".into())
            .is_some());
        app.finish_connect(Err(muxdrome_core::GSA_UNAVAILABLE.into()));
        assert_eq!(app.screen, Screen::Anisette);
        assert!(app.should_keep_login_password());
    }

    #[test]
    fn continue_without_prompt_or_password_is_noop() {
        let mut app = GuiApp::new();
        app.screen = Screen::Anisette;
        assert!(app.submit_anisette().is_none());
        assert!(!app.busy);
    }

    #[test]
    fn anisette_add_rejects_suggested_and_keeps_extras() {
        let mut app = GuiApp::new();
        app.screen = Screen::Anisette;
        app.prompt = Some(Prompt::Anisette {
            current: None,
            suggestions: vec!["https://ani.iloader.app".into()],
            extras: Vec::new(),
        });
        app.anisette_draft = "https://ani.iloader.app".into();
        app.add_anisette_extra();
        assert!(app.anisette_extras.is_empty());
        assert_eq!(app.error.as_deref(), Some("Already in the list."));
        app.error = None;
        app.anisette_draft = "https://ani.example.test".into();
        app.anisette_probe_id = 3;
        app.add_anisette_extra();
        assert_eq!(
            app.anisette_pending_extra.as_deref(),
            Some("https://ani.example.test")
        );
        app.apply_anisette_probe(3, "https://ani.example.test".into(), true);
        assert_eq!(
            app.anisette_extras,
            vec!["https://ani.example.test".to_string()]
        );
        assert!(app.anisette_draft.is_empty());
        app.remove_anisette_extra("https://ani.example.test");
        assert!(app.anisette_extras.is_empty());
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
