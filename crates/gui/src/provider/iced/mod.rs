//! iced provider: compact window, Apple ID connect / quit.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use iced::advanced::text as iced_text;
use iced::font::Weight;
use iced::widget::scrollable::Viewport;
use iced::widget::text::Shaping;
use iced::widget::{
    button, canvas, column, container, mouse_area, row, scrollable, stack, svg, text, text_editor,
    text_input, Space,
};
use iced::{
    keyboard, mouse, window, Alignment, Border, Color, Element, Fill, Font, Padding, Point,
    Radians, Rectangle, Renderer, Settings, Size, Subscription, Task, Theme,
};
use muxdrome_core::TwoFactorCallbackResponse;

use crate::common::account::{connect_on_worker, disconnect_on_worker};
use crate::common::app::{GuiApp, Screen, WINDOW_WIDTH};
use crate::common::copy;
use crate::common::icons;
use crate::common::interact::Prompt;
use crate::common::ipa::{format_file_size, inspect_ipa_on_worker, truncate_path_head};
use crate::common::logging;
use crate::common::signing::sign_ipa_on_worker;
use crate::common::status::{
    certs_on_worker, devices_on_worker, doctor_report, doctor_rows_text, snapshot_on_worker,
};
use crate::common::style::*;

mod fonts;

struct FontSet {
    text: Font,
    button: Font,
    toggle: Font,
    log: Font,
}

static FONTS: OnceLock<FontSet> = OnceLock::new();

const DEVICE_DROPDOWN_PADDING: f32 = 4.0;
const DEVICE_OPTION_GAP: f32 = 2.0;
const DEVICE_OPTION_HEIGHT: f32 = 46.0;
const DEVICE_OPTION_MARK_WIDTH: f32 = 14.0;
const MAX_VISIBLE_DEVICE_OPTIONS: usize = 10;
const LOG_SCROLL_ID: &str = "log-scroll";

fn font_set() -> &'static FontSet {
    FONTS
        .get()
        .expect("fonts are loaded before the window opens")
}

#[cfg(target_os = "macos")]
fn open_ipa_picker() -> Result<Option<PathBuf>, String> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};

    let mtm = MainThreadMarker::new()
        .ok_or_else(|| "The file picker must be opened on the main thread".to_string())?;
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(false);
    panel.setCanChooseFiles(true);
    panel.setAllowsMultipleSelection(false);

    if panel.runModal() != NSModalResponseOK {
        return Ok(None);
    }

    panel
        .URLs()
        .firstObject()
        .and_then(|url| url.to_file_path())
        .map(Some)
        .ok_or_else(|| "The file picker returned no file path".to_string())
}

#[cfg(not(target_os = "macos"))]
fn open_ipa_picker() -> Result<Option<PathBuf>, String> {
    Err(copy::FILE_PICKER_UNAVAILABLE.into())
}

pub fn run() -> anyhow::Result<()> {
    let loaded = fonts::Fonts::load();
    let set = FONTS.get_or_init(|| FontSet {
        text: loaded.text,
        button: loaded.button,
        toggle: loaded.toggle,
        log: loaded.log,
    });
    ::iced::daemon(CompactApp::boot, CompactApp::update, CompactApp::view)
        .title(CompactApp::title)
        .settings(Settings {
            default_font: set.text,
            fonts: loaded.data,
            default_text_size: FONT_SIZE.into(),
            antialiasing: true,
            ..Settings::default()
        })
        .subscription(CompactApp::subscription)
        .style(|_, _| iced::theme::Style {
            background_color: Color::TRANSPARENT,
            text_color: rgb(TEXT),
        })
        .run()
        .map_err(|err| anyhow::anyhow!("iced GUI failed: {err}"))
}

fn main_window_settings() -> window::Settings {
    window::Settings {
        size: Size::new(WINDOW_WIDTH, crate::common::HOME_HEIGHT),
        decorations: false,
        transparent: true,
        resizable: false,
        min_size: Some(Size::new(WINDOW_WIDTH, crate::common::HOME_HEIGHT)),
        ..Default::default()
    }
}

fn log_window_settings() -> window::Settings {
    window::Settings {
        size: Size::new(LOG_WINDOW_WIDTH, LOG_WINDOW_HEIGHT),
        decorations: false,
        transparent: true,
        resizable: true,
        min_size: Some(Size::new(LOG_WINDOW_MIN_WIDTH, LOG_WINDOW_MIN_HEIGHT)),
        ..Default::default()
    }
}

struct CompactApp {
    app: GuiApp,
    window_id: Option<window::Id>,
    log_window_id: Option<window::Id>,
    log_lines: Vec<logging::DisplayLine>,
    log_generation: u64,
    log_selection: logging::LineSelection,
    log_follow_bottom: bool,
    log_modifiers: keyboard::Modifiers,
    log_cursor: Point,
    log_context: Option<(Option<u64>, Point)>,
    last_height: f32,
    email: String,
    password: String,
    password_visible: bool,
    anisette: String,
    code: String,
    spin: f32,
    doctor_content: text_editor::Content,
    about_content: text_editor::Content,
    sign_error_content: text_editor::Content,
    cert_copied: Option<usize>,
    cert_copy_feedback_until: Option<Instant>,
    /// Device row shake animation progress, 1.0 → 0.0.
    device_shake: f32,
    doctor_copied: bool,
    doctor_copy_feedback_until: Option<Instant>,
    file_hovered: bool,
}

impl Default for CompactApp {
    fn default() -> Self {
        Self {
            app: GuiApp::new(),
            window_id: None,
            log_window_id: None,
            log_lines: Vec::new(),
            log_generation: 0,
            log_selection: logging::LineSelection::default(),
            log_follow_bottom: true,
            log_modifiers: keyboard::Modifiers::default(),
            log_cursor: Point::ORIGIN,
            log_context: None,
            last_height: crate::common::HOME_HEIGHT,
            email: String::new(),
            password: String::new(),
            password_visible: false,
            anisette: String::new(),
            code: String::new(),
            spin: 0.0,
            doctor_content: text_editor::Content::new(),
            about_content: text_editor::Content::with_text(&copy::about_text()),
            sign_error_content: text_editor::Content::new(),
            cert_copied: None,
            cert_copy_feedback_until: None,
            device_shake: 0.0,
            doctor_copied: false,
            doctor_copy_feedback_until: None,
            file_hovered: false,
        }
    }
}

#[derive(Clone)]
enum Message {
    WindowId(Option<window::Id>),
    Loaded(Result<muxdrome_core::DoctorSnapshot, String>),
    DevicesLoaded(Result<Vec<muxdrome_core::ListedDevice>, String>),
    CertsLoaded(Result<Vec<muxdrome_core::CertificateInfo>, String>),
    Tick,
    OpenWizard,
    ClickOn,
    ChooseIpa,
    ClearIpa,
    Sign,
    SignFinished(Result<PathBuf, String>),
    Install,
    InstallFinished(Result<(), String>),
    DismissInstallSuccess,
    SignErrorTextAction(text_editor::Action),
    FileHoverStarted,
    FileHoverEnded,
    IpaDropped(PathBuf),
    IpaInspected(PathBuf, Result<muxdrome_core::IpaInspection, String>),
    CopyDoctor(String),
    DoctorTextAction(text_editor::Action),
    AboutTextAction(text_editor::Action),
    CopyCert(usize, String),
    RequestRevoke(usize),
    ConfirmRevoke,
    CancelRevoke,
    RevokeFinished(Result<(), String>),
    ToggleMenu,
    CloseMenu,
    OpenDocker,
    OpenCerts,
    OpenLogs,
    LogWindowReady(window::Id),
    WindowClosed(window::Id),
    OpenAbout,
    LogScrolled(Viewport),
    SelectLogLine(u64),
    SelectAllLogs(window::Id),
    CopyLogs(window::Id),
    LogCursor(window::Id, Point),
    OpenLogContext(Option<u64>),
    CloseLogContext,
    CopyLogLine,
    ClearLogs,
    LogModifiers(keyboard::Modifiers),
    BackFromMenuPage,
    ToggleDeviceDropdown,
    SelectDevice(String),
    CancelDisconnect,
    Disconnect,
    DisconnectFinished(Result<String, String>),
    Back,
    EmailChanged(String),
    PasswordChanged(String),
    TogglePasswordVisible,
    Login,
    ConnectFinished(Result<(), String>),
    AnisetteChanged(String),
    AddAnisette,
    RemoveAnisette(String),
    SubmitAnisette,
    CodeChanged(String),
    TwoFactor(TwoFactorAction),
    NeedAnotherWay,
    Close,
    Drag,
    CloseLogs,
    DragLogs,
    ResizeLogs(crate::chrome::ResizeEdge),
}

#[derive(Clone)]
enum TwoFactorAction {
    Submit,
    Resend,
    Devices,
    Sms(u32),
    Abort,
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PasswordChanged(_) => f.write_str("PasswordChanged(***)"),
            Self::WindowId(_) => f.write_str("WindowId"),
            Self::Loaded(_) => f.write_str("Loaded"),
            Self::DevicesLoaded(_) => f.write_str("DevicesLoaded"),
            Self::CertsLoaded(_) => f.write_str("CertsLoaded"),
            Self::Tick => f.write_str("Tick"),
            Self::OpenWizard => f.write_str("OpenWizard"),
            Self::ClickOn => f.write_str("ClickOn"),
            Self::ChooseIpa => f.write_str("ChooseIpa"),
            Self::ClearIpa => f.write_str("ClearIpa"),
            Self::Sign => f.write_str("Sign"),
            Self::SignFinished(_) => f.write_str("SignFinished"),
            Self::Install => f.write_str("Install"),
            Self::InstallFinished(_) => f.write_str("InstallFinished"),
            Self::DismissInstallSuccess => f.write_str("DismissInstallSuccess"),
            Self::SignErrorTextAction(_) => f.write_str("SignErrorTextAction"),
            Self::FileHoverStarted => f.write_str("FileHoverStarted"),
            Self::FileHoverEnded => f.write_str("FileHoverEnded"),
            Self::IpaDropped(_) => f.write_str("IpaDropped"),
            Self::IpaInspected(_, _) => f.write_str("IpaInspected"),
            Self::CopyDoctor(_) => f.write_str("CopyDoctor"),
            Self::DoctorTextAction(_) => f.write_str("DoctorTextAction"),
            Self::AboutTextAction(_) => f.write_str("AboutTextAction"),
            Self::CopyCert(_, _) => f.write_str("CopyCert"),
            Self::RequestRevoke(_) => f.write_str("RequestRevoke"),
            Self::ConfirmRevoke => f.write_str("ConfirmRevoke"),
            Self::CancelRevoke => f.write_str("CancelRevoke"),
            Self::RevokeFinished(_) => f.write_str("RevokeFinished"),
            Self::ToggleMenu => f.write_str("ToggleMenu"),
            Self::CloseMenu => f.write_str("CloseMenu"),
            Self::OpenDocker => f.write_str("OpenDocker"),
            Self::OpenCerts => f.write_str("OpenCerts"),
            Self::OpenLogs => f.write_str("OpenLogs"),
            Self::LogWindowReady(_) => f.write_str("LogWindowReady"),
            Self::WindowClosed(_) => f.write_str("WindowClosed"),
            Self::OpenAbout => f.write_str("OpenAbout"),
            Self::LogScrolled(_) => f.write_str("LogScrolled"),
            Self::SelectLogLine(_) => f.write_str("SelectLogLine"),
            Self::SelectAllLogs(_) => f.write_str("SelectAllLogs"),
            Self::CopyLogs(_) => f.write_str("CopyLogs"),
            Self::LogCursor(_, _) => f.write_str("LogCursor"),
            Self::OpenLogContext(_) => f.write_str("OpenLogContext"),
            Self::CloseLogContext => f.write_str("CloseLogContext"),
            Self::CopyLogLine => f.write_str("CopyLogLine"),
            Self::ClearLogs => f.write_str("ClearLogs"),
            Self::LogModifiers(_) => f.write_str("LogModifiers"),
            Self::BackFromMenuPage => f.write_str("BackFromMenuPage"),
            Self::ToggleDeviceDropdown => f.write_str("ToggleDeviceDropdown"),
            Self::SelectDevice(_) => f.write_str("SelectDevice"),
            Self::CancelDisconnect => f.write_str("CancelDisconnect"),
            Self::Disconnect => f.write_str("Disconnect"),
            Self::DisconnectFinished(_) => f.write_str("DisconnectFinished"),
            Self::Back => f.write_str("Back"),
            Self::EmailChanged(_) => f.write_str("EmailChanged"),
            Self::TogglePasswordVisible => f.write_str("TogglePasswordVisible"),
            Self::Login => f.write_str("Login"),
            Self::ConnectFinished(_) => f.write_str("ConnectFinished"),
            Self::AnisetteChanged(_) => f.write_str("AnisetteChanged"),
            Self::AddAnisette => f.write_str("AddAnisette"),
            Self::RemoveAnisette(_) => f.write_str("RemoveAnisette"),
            Self::SubmitAnisette => f.write_str("SubmitAnisette"),
            Self::CodeChanged(_) => f.write_str("CodeChanged"),
            Self::TwoFactor(_) => f.write_str("TwoFactor"),
            Self::NeedAnotherWay => f.write_str("NeedAnotherWay"),
            Self::Close => f.write_str("Close"),
            Self::Drag => f.write_str("Drag"),
            Self::CloseLogs => f.write_str("CloseLogs"),
            Self::DragLogs => f.write_str("DragLogs"),
            Self::ResizeLogs(edge) => write!(f, "ResizeLogs({edge:?})"),
        }
    }
}

impl CompactApp {
    fn boot() -> (Self, Task<Message>) {
        let mut app = Self::default();
        let (id, opened) = window::open(main_window_settings());
        app.window_id = Some(id);
        let refresh = app.start_refresh();
        (
            app,
            Task::batch([refresh, opened.map(|id| Message::WindowId(Some(id)))]),
        )
    }

    fn title(&self, id: window::Id) -> String {
        if self.log_window_id == Some(id) {
            copy::LOGS_TITLE.to_string()
        } else {
            copy::TITLE.to_string()
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            ::iced::time::every(Duration::from_millis(50)).map(|_| Message::Tick),
            ::iced::event::listen_with(|event, _, id| match event {
                iced::Event::Window(window::Event::Closed) => Some(Message::WindowClosed(id)),
                iced::Event::Window(window::Event::FileDropped(path)) => {
                    Some(Message::IpaDropped(path))
                }
                iced::Event::Window(window::Event::FileHovered(_)) => {
                    Some(Message::FileHoverStarted)
                }
                iced::Event::Window(window::Event::FilesHoveredLeft) => {
                    Some(Message::FileHoverEnded)
                }
                iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::LogCursor(id, position))
                }
                iced::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                    Some(Message::LogModifiers(modifiers))
                }
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    modifiers,
                    repeat: false,
                    ..
                }) => {
                    let command = modifiers.command() || modifiers.control();
                    match key.as_ref() {
                        keyboard::Key::Character("c") if command => Some(Message::CopyLogs(id)),
                        keyboard::Key::Character("a") if command => {
                            Some(Message::SelectAllLogs(id))
                        }
                        _ => Some(Message::LogModifiers(modifiers)),
                    }
                }
                iced::Event::Keyboard(keyboard::Event::KeyReleased { modifiers, .. }) => {
                    Some(Message::LogModifiers(modifiers))
                }
                _ => None,
            }),
        ])
    }

    fn start_refresh(&mut self) -> Task<Message> {
        if !self.app.begin_refresh() {
            return Task::none();
        }
        Task::perform(snapshot_on_worker(), Message::Loaded)
    }

    fn start_device_refresh(&mut self) -> Task<Message> {
        if !self.app.begin_device_refresh() {
            return Task::none();
        }
        Task::perform(devices_on_worker(), Message::DevicesLoaded)
    }

    fn start_certs_refresh(&mut self) -> Task<Message> {
        if !self.app.begin_certs_refresh() {
            return Task::none();
        }
        Task::perform(
            certs_on_worker(self.app.bridge.clone()),
            Message::CertsLoaded,
        )
    }

    fn start_ipa_inspection(&mut self, path: PathBuf) -> Task<Message> {
        if !self.app.select_ipa_path(path.clone()) {
            return Task::none();
        }
        Task::perform(inspect_ipa_on_worker(path.clone()), move |result| {
            Message::IpaInspected(path, result)
        })
    }

    fn shake_window(&self) -> Task<Message> {
        match self.window_id {
            Some(id) => window::run(id, |handle| crate::chrome::shake(handle)).discard(),
            None => Task::none(),
        }
    }

    fn start_login(&mut self) -> Task<Message> {
        if self.app.waiting_password_retry() {
            let password = self.password.clone();
            self.app.submit_password_retry(password);
            self.password_visible = false;
            return Task::none();
        }
        if self.app.signing {
            self.app.submit_sign_password(self.password.clone());
            self.hide_password();
            return Task::none();
        }
        let Some(bridge) = self
            .app
            .begin_login(self.email.clone(), self.password.clone())
        else {
            self.password_visible = false;
            return Task::none();
        };
        self.password_visible = false;
        Task::perform(connect_on_worker(bridge), Message::ConnectFinished)
    }

    fn hide_password(&mut self) {
        self.password.clear();
        self.password_visible = false;
    }

    fn start_disconnect(&mut self) -> Task<Message> {
        if !self.app.begin_disconnect() {
            return Task::none();
        }
        Task::perform(disconnect_on_worker(), Message::DisconnectFinished)
    }

    fn start_sign(&mut self) -> Task<Message> {
        let (progress_tx, progress_rx) = mpsc::channel();
        let Some((path, udid, bridge)) = self.app.begin_sign(progress_rx) else {
            return Task::none();
        };
        Task::perform(
            sign_ipa_on_worker(path, udid, bridge, progress_tx),
            Message::SignFinished,
        )
    }

    fn start_install(&mut self) -> Task<Message> {
        use crate::common::app::InstallRequest;
        let (progress_tx, progress_rx) = mpsc::channel();
        match self.app.begin_install(progress_rx) {
            InstallRequest::Start(path, udid) => Task::perform(
                crate::common::install::install_ipa_on_worker(path, udid, progress_tx),
                Message::InstallFinished,
            ),
            InstallRequest::NeedDevice => {
                self.device_shake = 1.0;
                Task::none()
            }
            InstallRequest::Unavailable => Task::none(),
        }
    }

    fn resize_if_needed(&mut self) -> Task<Message> {
        let height = self.app.window_height();
        if (height - self.last_height).abs() <= f32::EPSILON {
            return Task::none();
        }
        match self.window_id {
            Some(id) => {
                self.last_height = height;
                window::resize(id, ::iced::Size::new(WINDOW_WIDTH, height))
            }
            None => Task::none(),
        }
    }

    fn sync_doctor_content(&mut self) {
        let text = self
            .app
            .snapshot
            .as_ref()
            .map(doctor_rows_text)
            .unwrap_or_else(|| {
                if self.app.loading {
                    "Loading…".into()
                } else {
                    copy::LOAD_ERROR.into()
                }
            });
        if self.doctor_content.text() != text {
            self.doctor_content = text_editor::Content::with_text(&text);
        }
    }

    fn sync_sign_error_content(&mut self) {
        let text = self.app.sign_error.as_deref().unwrap_or_default();
        if self.sign_error_content.text() != text {
            self.sign_error_content = text_editor::Content::with_text(text);
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = match message {
            Message::WindowId(id) => {
                self.window_id = id;
                match id {
                    Some(id) => window::run(id, |handle| {
                        crate::chrome::apply_corner_radius(handle, WINDOW_RADIUS);
                    })
                    .discard(),
                    None => Task::none(),
                }
            }
            Message::Loaded(result) => {
                self.app.finish_refresh(result);
                if self.app.screen == Screen::Doctor {
                    self.sync_doctor_content();
                }
                Task::none()
            }
            Message::DevicesLoaded(result) => {
                self.app.finish_device_refresh(result);
                Task::none()
            }
            Message::Tick => {
                if self
                    .doctor_copy_feedback_until
                    .is_some_and(|until| Instant::now() >= until)
                {
                    self.doctor_copy_feedback_until = None;
                    self.doctor_copied = false;
                }
                if self
                    .cert_copy_feedback_until
                    .is_some_and(|until| Instant::now() >= until)
                {
                    self.cert_copy_feedback_until = None;
                    self.cert_copied = None;
                }
                let poll = self.app.poll_worker();
                if poll.prompt_changed {
                    self.sync_drafts();
                }
                if self.app.screen == Screen::Anisette {
                    self.anisette = self.app.anisette_draft.clone();
                }
                if self.app.anisette_checking()
                    || self.app.anisette_adding()
                    || self.app.anisette_probes_pending()
                    || self.app.signing
                {
                    self.spin = (self.spin + 0.28) % std::f32::consts::TAU;
                }
                if self.app.device_dropdown_open {
                    self.spin = (self.spin + 0.12) % std::f32::consts::TAU;
                }
                if self.app.certs_loading {
                    self.spin = (self.spin + 0.28) % std::f32::consts::TAU;
                }
                if self.device_shake > 0.0 {
                    self.device_shake = (self.device_shake - 0.08).max(0.0);
                }
                if self.app.begin_device_refresh() {
                    return Task::perform(devices_on_worker(), Message::DevicesLoaded);
                }
                self.sync_log_lines()
            }
            Message::OpenWizard => {
                self.app.open_connect_wizard();
                self.email = self.app.login_email.clone();
                self.hide_password();
                Task::none()
            }
            Message::ClickOn => {
                self.app.click_on();
                Task::none()
            }
            Message::ChooseIpa => {
                if !self.app.busy
                    && self.app.account_on()
                    && matches!(self.app.screen, Screen::Home | Screen::IpaPreview)
                    && !self.app.device_dropdown_open
                {
                    match open_ipa_picker() {
                        Ok(Some(path)) => self.start_ipa_inspection(path),
                        Ok(None) => Task::none(),
                        Err(error) => {
                            self.app.report_ipa_error(error);
                            Task::none()
                        }
                    }
                } else {
                    Task::none()
                }
            }
            Message::ClearIpa => {
                if !self.app.busy && !self.app.device_dropdown_open {
                    self.app.clear_ipa();
                }
                Task::none()
            }
            Message::Sign => self.start_sign(),
            Message::SignFinished(result) => {
                let path = self.app.finish_sign(result);
                self.sync_sign_error_content();
                if let Some(path) = path {
                    self.start_ipa_inspection(path)
                } else {
                    Task::none()
                }
            }
            Message::Install => self.start_install(),
            Message::InstallFinished(result) => {
                self.app.finish_install(result);
                Task::none()
            }
            Message::DismissInstallSuccess => {
                self.app.dismiss_install_success();
                Task::none()
            }
            Message::SignErrorTextAction(action) => {
                if !action.is_edit() {
                    self.sign_error_content.perform(action);
                }
                Task::none()
            }
            Message::FileHoverStarted => {
                self.file_hovered = true;
                Task::none()
            }
            Message::FileHoverEnded => {
                self.file_hovered = false;
                Task::none()
            }
            Message::IpaDropped(path) => {
                self.file_hovered = false;
                if !self.app.busy
                    && self.app.account_on()
                    && self.app.screen == Screen::Home
                    && !self.app.device_dropdown_open
                {
                    self.start_ipa_inspection(path)
                } else {
                    Task::none()
                }
            }
            Message::IpaInspected(path, result) => {
                self.app.finish_ipa_inspection(&path, result);
                Task::none()
            }
            Message::CopyDoctor(report) => {
                self.doctor_copied = true;
                self.doctor_copy_feedback_until = Some(Instant::now() + Duration::from_millis(300));
                iced::clipboard::write(report)
            }
            Message::DoctorTextAction(action) => {
                if !action.is_edit() {
                    self.doctor_content.perform(action);
                }
                Task::none()
            }
            Message::AboutTextAction(action) => {
                if !action.is_edit() {
                    self.about_content.perform(action);
                }
                Task::none()
            }
            Message::ToggleMenu => {
                self.doctor_copied = false;
                self.doctor_copy_feedback_until = None;
                self.app.toggle_menu();
                Task::none()
            }
            Message::CloseMenu => {
                self.doctor_copied = false;
                self.doctor_copy_feedback_until = None;
                self.app.close_menu();
                Task::none()
            }
            Message::OpenDocker => {
                self.app.open_doctor();
                if self.app.screen == Screen::Doctor {
                    self.sync_doctor_content();
                }
                Task::none()
            }
            Message::OpenCerts => {
                if self.app.open_certs() {
                    return self.start_certs_refresh();
                }
                Task::none()
            }
            Message::OpenLogs => {
                self.app.close_menu();
                self.open_log_window()
            }
            Message::LogWindowReady(id) => window::run(id, |handle| {
                crate::chrome::apply_log_window_chrome(
                    handle,
                    WINDOW_RADIUS,
                    LOG_WINDOW_MIN_WIDTH,
                    LOG_WINDOW_MIN_HEIGHT,
                );
            })
            .discard(),
            Message::WindowClosed(id) => {
                if self.log_window_id == Some(id) {
                    self.log_window_id = None;
                    self.log_context = None;
                    Task::none()
                } else if self.window_id == Some(id) {
                    self.close_all_windows()
                } else {
                    Task::none()
                }
            }
            Message::LogScrolled(viewport) => {
                let view = viewport.bounds().height;
                let content = viewport.content_bounds().height;
                self.log_follow_bottom = logging::scrollbar_at_bottom(
                    viewport.absolute_offset().y,
                    (content - view).max(0.0),
                );
                Task::none()
            }
            Message::SelectLogLine(seq) => {
                if self.log_modifiers.shift() {
                    self.log_selection.shift_click(seq);
                } else {
                    self.log_selection.click(seq);
                }
                Task::none()
            }
            Message::SelectAllLogs(id) => {
                if self.log_window_id == Some(id) {
                    self.log_selection.select_all(&self.log_lines);
                }
                Task::none()
            }
            Message::CopyLogs(id) => {
                if self.log_window_id == Some(id) {
                    iced::clipboard::write(self.log_selection.copy_text(&self.log_lines))
                } else {
                    Task::none()
                }
            }
            Message::LogCursor(id, position) => {
                if self.log_window_id == Some(id) {
                    self.log_cursor = position;
                }
                Task::none()
            }
            Message::OpenLogContext(seq) => {
                if let Some(seq) = seq {
                    self.log_selection.click(seq);
                }
                self.log_context = Some((seq, self.log_cursor));
                Task::none()
            }
            Message::CloseLogContext => {
                self.log_context = None;
                Task::none()
            }
            Message::CopyLogLine => {
                let text = self
                    .log_context
                    .and_then(|(seq, _)| seq)
                    .and_then(|seq| logging::line_body(&self.log_lines, seq))
                    .unwrap_or_default();
                self.log_context = None;
                if text.is_empty() {
                    Task::none()
                } else {
                    iced::clipboard::write(text)
                }
            }
            Message::ClearLogs => {
                self.log_context = None;
                self.log_selection = logging::LineSelection::default();
                logging::clear();
                self.sync_log_lines()
            }
            Message::LogModifiers(modifiers) => {
                self.log_modifiers = modifiers;
                Task::none()
            }
            Message::OpenAbout => {
                self.app.open_about();
                Task::none()
            }
            Message::BackFromMenuPage => {
                self.app.back_from_menu_page();
                Task::none()
            }
            Message::CertsLoaded(result) => {
                self.app.finish_certs_refresh(result);
                Task::none()
            }
            Message::CopyCert(index, text) => {
                self.cert_copied = Some(index);
                self.cert_copy_feedback_until = Some(Instant::now() + Duration::from_millis(300));
                iced::clipboard::write(text)
            }
            Message::RequestRevoke(index) => {
                self.app.request_revoke(index);
                Task::none()
            }
            Message::CancelRevoke => {
                self.app.cancel_revoke();
                Task::none()
            }
            Message::ConfirmRevoke => {
                if let Some(serial) = self.app.begin_revoke() {
                    return Task::perform(
                        crate::common::status::revoke_cert_on_worker(
                            serial,
                            self.app.bridge.clone(),
                        ),
                        Message::RevokeFinished,
                    );
                }
                Task::none()
            }
            Message::RevokeFinished(result) => {
                self.app.finish_revoke(result);
                if !self.app.certs_loaded && self.app.screen == Screen::Certs && !self.app.revoking
                {
                    // Refresh the list after a successful revoke.
                    return self.start_certs_refresh();
                }
                Task::none()
            }
            Message::ToggleDeviceDropdown => {
                if !self.app.busy && self.app.toggle_device_dropdown() {
                    self.start_device_refresh()
                } else {
                    Task::none()
                }
            }
            Message::SelectDevice(udid) => {
                if !self.app.busy {
                    self.app.select_device(&udid);
                }
                Task::none()
            }
            Message::CancelDisconnect => {
                self.app.cancel_disconnect();
                Task::none()
            }
            Message::Disconnect => self.start_disconnect(),
            Message::DisconnectFinished(result) => {
                self.app.finish_disconnect(result);
                if self.app.screen == Screen::Doctor {
                    self.sync_doctor_content();
                }
                Task::none()
            }
            Message::Back => {
                if self.app.busy {
                    self.app.cancel_connect();
                } else {
                    self.app.back_from_wizard();
                }
                self.hide_password();
                Task::none()
            }
            Message::EmailChanged(value) => {
                self.email = value;
                Task::none()
            }
            Message::PasswordChanged(value) => {
                if !self.app.login_connecting() {
                    self.password = value;
                }
                Task::none()
            }
            Message::TogglePasswordVisible => {
                if !self.app.login_connecting() {
                    self.password_visible = !self.password_visible;
                }
                Task::none()
            }
            Message::Login => {
                let missing_password = self.password.is_empty();
                let task = self.start_login();
                if missing_password {
                    Task::batch([task, self.shake_window()])
                } else {
                    task
                }
            }
            Message::ConnectFinished(result) => {
                self.app.finish_connect(result);
                if !self.app.should_keep_login_password() {
                    self.hide_password();
                }
                self.code.clear();
                self.start_refresh()
            }
            Message::AnisetteChanged(value) => {
                if !self.app.anisette_checking() && !self.app.anisette_adding() {
                    self.anisette = value;
                    self.app.anisette_draft = self.anisette.clone();
                }
                Task::none()
            }
            Message::AddAnisette => {
                self.app.anisette_draft = self.anisette.clone();
                self.app.add_anisette_extra();
                self.anisette = self.app.anisette_draft.clone();
                Task::none()
            }
            Message::RemoveAnisette(url) => {
                self.app.remove_anisette_extra(&url);
                Task::none()
            }
            Message::SubmitAnisette => {
                self.app.anisette_draft = self.anisette.clone();
                let retry = self.app.submit_anisette();
                self.anisette = self.app.anisette_draft.clone();
                match retry {
                    Some(bridge) => {
                        Task::perform(connect_on_worker(bridge), Message::ConnectFinished)
                    }
                    None => Task::none(),
                }
            }
            Message::CodeChanged(value) => {
                self.code = value;
                Task::none()
            }
            Message::TwoFactor(action) => {
                let response = match action {
                    TwoFactorAction::Submit => {
                        TwoFactorCallbackResponse::SubmitCode(self.code.trim().to_string())
                    }
                    TwoFactorAction::Resend => TwoFactorCallbackResponse::ResendCode,
                    TwoFactorAction::Devices => TwoFactorCallbackResponse::SendToDevices,
                    TwoFactorAction::Sms(id) => TwoFactorCallbackResponse::SendSms(id),
                    TwoFactorAction::Abort => TwoFactorCallbackResponse::Abort,
                };
                self.app.submit_two_factor(response);
                self.code.clear();
                Task::none()
            }
            Message::NeedAnotherWay => {
                self.app.open_two_factor_methods();
                Task::none()
            }
            Message::Close => self.close_all_windows(),
            Message::Drag => match self.window_id {
                Some(id) => window::drag(id),
                None => Task::none(),
            },
            Message::CloseLogs => match self.log_window_id.take() {
                Some(id) => window::close(id),
                None => Task::none(),
            },
            Message::DragLogs => match self.log_window_id {
                Some(id) => window::drag(id),
                None => Task::none(),
            },
            Message::ResizeLogs(edge) => match self.log_window_id {
                Some(id) => window::run(id, move |handle| {
                    crate::chrome::start_resize(handle, edge);
                })
                .discard(),
                None => Task::none(),
            },
        };
        Task::batch([task, self.resize_if_needed()])
    }

    fn open_log_window(&mut self) -> Task<Message> {
        if let Some(id) = self.log_window_id {
            return window::gain_focus(id);
        }
        self.log_follow_bottom = true;
        let follow = self.sync_log_lines();
        let (id, opened) = window::open(log_window_settings());
        self.log_window_id = Some(id);
        Task::batch([follow, opened.map(Message::LogWindowReady)])
    }

    fn close_all_windows(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        if let Some(id) = self.log_window_id.take() {
            tasks.push(window::close(id));
        }
        if let Some(id) = self.window_id.take() {
            tasks.push(window::close(id));
        }
        tasks.push(iced::exit());
        Task::batch(tasks)
    }

    fn sync_log_lines(&mut self) -> Task<Message> {
        let (generation, lines) = logging::snapshot();
        if generation == self.log_generation {
            return Task::none();
        }
        self.log_generation = generation;
        self.log_selection.retain(&lines);
        if let Some((Some(seq), _)) = self.log_context {
            if logging::line_body(&lines, seq).is_none() {
                self.log_context = None;
            }
        }
        self.log_lines = lines;
        if !self.log_follow_bottom {
            return Task::none();
        }
        iced::widget::operation::snap_to_end(LOG_SCROLL_ID)
    }

    fn sync_drafts(&mut self) {
        if self.app.waiting_password_retry() {
            self.hide_password();
        }
        if let Some(value) = self.app.prompt_prefill() {
            match self.app.screen {
                Screen::Anisette => self.anisette = value,
                Screen::Login => self.email = value,
                _ => {}
            }
        } else if self.app.screen == Screen::Anisette && !self.app.anisette_draft.is_empty() {
            self.anisette = self.app.anisette_draft.clone();
        }
    }

    fn view(&self, window: window::Id) -> Element<'_, Message> {
        if self.log_window_id == Some(window) {
            return self.logs_view();
        }
        self.compact_view()
    }

    fn compact_view(&self) -> Element<'_, Message> {
        let body = match self.app.screen {
            Screen::Home => self.home(),
            Screen::IpaPreview => self.home(),
            Screen::Doctor => self.doctor(),
            Screen::Certs => self.certs(),
            Screen::About => self.about(),
            Screen::ConfirmDisconnect => self.confirm(),
            Screen::Login => self.login(),
            Screen::Anisette => self.anisette(),
            Screen::TwoFactor => self.two_factor(),
        };
        let base_content = column![self.titlebar(), body].width(Fill);
        let mut content: Element<'_, Message> = if self.app.menu_open {
            stack![
                base_content,
                mouse_area(Space::new().width(Fill).height(Fill))
                    .on_press(Message::CloseMenu)
                    .interaction(mouse::Interaction::Idle),
                container(self.menu_dropdown()).padding(Padding {
                    top: MENU_DROPDOWN_TOP,
                    left: MENU_LEFT,
                    ..Padding::default()
                }),
                container(hamburger_button(true, true)).padding(Padding {
                    top: MENU_BUTTON_TOP,
                    left: MENU_LEFT,
                    ..Padding::default()
                }),
            ]
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            base_content.into()
        };
        // Revoke confirmation overlay.
        if let Some(index) = self.app.revoke_confirm {
            if let Some(cert) = self.app.certs.get(index) {
                content = stack![content, self.revoke_confirm_dialog(cert, index)]
                    .width(Fill)
                    .height(Fill)
                    .into();
            }
        }
        container(content)
            .width(Fill)
            .height(Fill)
            .padding(Padding {
                top: WINDOW_BORDER_TOP_WIDTH,
                right: WINDOW_BORDER_WIDTH,
                bottom: WINDOW_BORDER_WIDTH,
                left: WINDOW_BORDER_WIDTH,
            })
            .style(move |_| container::Style {
                background: Some(rgb(BODY).into()),
                text_color: Some(rgb(TEXT)),
                border: Border {
                    color: rgb(SOFT_BLACK),
                    width: WINDOW_BORDER_WIDTH,
                    radius: WINDOW_RADIUS.into(),
                },
                ..Default::default()
            })
            .into()
    }

    fn logs_view(&self) -> Element<'_, Message> {
        let bar = container(
            row![
                label(copy::LOGS_TITLE, BAR_TITLE_SIZE)
                    .font(weight(Weight::Semibold))
                    .width(Fill)
                    .align_x(Alignment::Center),
                mouse_area(bar_button(icons::X, Alignment::End)).on_press(Message::CloseLogs),
            ]
            .align_y(Alignment::Center),
        )
        .width(Fill)
        .height(BAR_HEIGHT)
        .align_y(Alignment::Center)
        .style(move |_| container::Style {
            background: Some(rgb(LOG_FRAME).into()),
            text_color: Some(rgb(WHITE)),
            ..Default::default()
        });
        let titlebar = mouse_area(bar).on_press(Message::DragLogs);
        let body = container(self.log_body())
            .width(Fill)
            .height(Fill)
            .style(|_| container::Style {
                background: Some(rgb(BODY).into()),
                text_color: Some(rgb(TEXT)),
                ..Default::default()
            });
        let frame = container(column![titlebar, body].width(Fill).height(Fill))
            .width(Fill)
            .height(Fill)
            .padding(Padding {
                top: WINDOW_BORDER_TOP_WIDTH,
                right: WINDOW_BORDER_WIDTH,
                bottom: WINDOW_BORDER_WIDTH,
                left: WINDOW_BORDER_WIDTH,
            })
            .style(move |_| container::Style {
                background: Some(rgb(BODY).into()),
                text_color: Some(rgb(TEXT)),
                border: Border {
                    color: rgb(LOG_FRAME),
                    width: WINDOW_BORDER_WIDTH,
                    radius: WINDOW_RADIUS.into(),
                },
                ..Default::default()
            });
        if let Some((seq, point)) = self.log_context {
            stack![
                frame,
                log_resize_overlay(),
                log_context_overlay(point, seq.is_some())
            ]
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            stack![frame, log_resize_overlay()]
                .width(Fill)
                .height(Fill)
                .into()
        }
    }

    fn log_body(&self) -> Element<'_, Message> {
        let wrapping = if crate::chrome::is_resizing() {
            text::Wrapping::None
        } else {
            text::Wrapping::WordOrGlyph
        };
        let inner: Element<'_, Message> = if self.log_lines.is_empty() {
            container(
                label(copy::LOGS_EMPTY, SMALL_SIZE)
                    .font(font_set().log)
                    .shaping(log_line_shaping(copy::LOGS_EMPTY))
                    .color(rgb(MUTED)),
            )
            .width(Fill)
            .height(Fill)
            .padding(8.0)
            .into()
        } else {
            let digits =
                logging::gutter_digits(self.log_lines.last().map(|line| line.seq).unwrap_or(0));
            let gutter_width = log_gutter_width(digits);
            let mut rows = column![];
            for line in &self.log_lines {
                let selected = self.log_selection.contains(&self.log_lines, line.seq);
                let seq_color = if selected { TEXT } else { MUTED };
                let body_color = match line.level {
                    log::Level::Error => DANGER,
                    _ => TEXT,
                };
                let gutter_bg = if selected {
                    LOG_GUTTER_SELECTED_BG
                } else {
                    LOG_GUTTER_BG
                };
                let body_bg = if selected { DROP_HOVER_BG } else { BODY };
                let gutter = container(
                    label(line.seq.to_string(), SMALL_SIZE)
                        .font(font_set().log)
                        .color(rgb(seq_color))
                        .width(Fill)
                        .align_x(Alignment::End),
                )
                .width(gutter_width)
                .height(Fill)
                .padding(Padding {
                    top: 1.0,
                    right: 6.0,
                    bottom: 1.0,
                    left: 6.0,
                })
                .style(move |_| container::Style {
                    background: Some(rgb(gutter_bg).into()),
                    ..Default::default()
                });
                let rule = container(Space::new().width(1.0).height(Fill))
                    .width(1.0)
                    .style(|_| container::Style {
                        background: Some(rgb(LINE).into()),
                        ..Default::default()
                    });
                let body_text = line.body();
                let shaping = log_line_shaping(&body_text);
                let body = container(
                    label(body_text, SMALL_SIZE)
                        .font(font_set().log)
                        .shaping(shaping)
                        .color(rgb(body_color))
                        .wrapping(wrapping)
                        .width(Fill),
                )
                .width(Fill)
                .padding(Padding {
                    top: 1.0,
                    right: 8.0,
                    bottom: 1.0,
                    left: 8.0,
                })
                .style(move |_| container::Style {
                    background: Some(rgb(body_bg).into()),
                    ..Default::default()
                });
                rows = rows.push(
                    mouse_area(
                        row![gutter, rule, body]
                            .width(Fill)
                            .align_y(Alignment::Start),
                    )
                    .on_press(Message::SelectLogLine(line.seq))
                    .on_right_press(Message::OpenLogContext(Some(line.seq))),
                );
            }
            scrollable(rows)
                .id(LOG_SCROLL_ID)
                .on_scroll(Message::LogScrolled)
                .width(Fill)
                .height(Fill)
                .into()
        };
        mouse_area(inner)
            .on_right_press(Message::OpenLogContext(None))
            .into()
    }

    fn titlebar(&self) -> Element<'_, Message> {
        let bar = container(
            row![
                container(hamburger_button(self.app.menu_open, !self.app.menu_open)).padding(
                    Padding {
                        top: MENU_BUTTON_TOP,
                        left: MENU_LEFT,
                        right: MENU_SHIFT_X,
                        ..Padding::default()
                    }
                ),
                label(copy::TITLE, BAR_TITLE_SIZE)
                    .font(weight(Weight::Semibold))
                    .width(Fill)
                    .align_x(Alignment::Center),
                mouse_area(bar_button(icons::X, Alignment::End)).on_press(Message::Close),
            ]
            .align_y(Alignment::Center)
            .padding(Padding {
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            }),
        )
        .width(Fill)
        .height(BAR_HEIGHT)
        .align_y(Alignment::Center)
        .style(move |_| container::Style {
            background: Some(rgb(SOFT_BLACK).into()),
            text_color: Some(rgb(WHITE)),
            ..Default::default()
        });
        mouse_area(bar).on_press(Message::Drag).into()
    }

    fn home(&self) -> Element<'_, Message> {
        if self.app.screen == Screen::IpaPreview && self.app.install_success {
            return self.install_success_view();
        }
        let on = self.app.account_on();
        let busy = self.app.busy;
        let toggle_row = if on {
            row![
                spaced_label(copy::ON, if busy { OFF_GRAY } else { TEXT }),
                Space::new().width(Fill),
                knob(true, busy)
            ]
        } else {
            row![
                knob(false, busy),
                Space::new().width(Fill),
                spaced_label(copy::OFF, OFF_GRAY)
            ]
        };
        let (left, right) = if on {
            (TOGGLE_PAD_FAR, TOGGLE_PAD_NEAR)
        } else {
            (TOGGLE_PAD_NEAR, TOGGLE_PAD_FAR)
        };
        let toggle = container(toggle_row.align_y(Alignment::Center))
            .padding(Padding {
                top: 0.0,
                right: right + TOGGLE_BORDER,
                bottom: 0.0,
                left: left + TOGGLE_BORDER,
            })
            .width(Fill)
            .height(TOGGLE_HEIGHT)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                background: Some(rgb(if busy { BODY } else { PILL_BG }).into()),
                border: Border {
                    color: rgb(if busy { LINE } else { PILL_BORDER }),
                    width: TOGGLE_BORDER,
                    radius: (TOGGLE_HEIGHT / 2.0).into(),
                },
                ..Default::default()
            });
        let toggle: Element<'_, Message> = if busy {
            toggle.into()
        } else {
            mouse_area(toggle)
                .on_press(if on {
                    Message::ClickOn
                } else {
                    Message::OpenWizard
                })
                .into()
        };

        let device_icon_element = if busy && self.app.device_row_icon() == "iPad" {
            icon_with_color(icons::IPAD, FONT_SIZE, OFF_GRAY)
        } else {
            device_icon(self.app.device_row_icon(), FONT_SIZE)
        };
        let device_label = self.app.device_row_label();
        let device_label_color = if busy || device_label == copy::NO_DEVICE_SELECTED {
            OFF_GRAY
        } else {
            TEXT
        };
        let shake_offset = if self.device_shake > 0.0 {
            (self.device_shake * std::f32::consts::PI * 4.0).sin() * 4.0 * self.device_shake
        } else {
            0.0
        };
        let base_pad = SELECT_PAD_X + 1.0;
        let device = container(
            row![
                device_icon_element,
                label(device_label, FONT_SIZE)
                    .color(rgb(device_label_color))
                    .width(Fill)
                    .wrapping(text::Wrapping::None),
                icon_with_color(
                    icons::CHEVRON_DOWN,
                    CHEVRON_SIZE,
                    if busy { OFF_GRAY } else { MUTED },
                ),
            ]
            .spacing(SELECT_GAP)
            .align_y(Alignment::Center),
        )
        .padding(Padding {
            top: 0.0,
            right: base_pad - shake_offset,
            bottom: 0.0,
            left: base_pad + shake_offset,
        })
        .width(Fill)
        .height(CONTROL_HEIGHT)
        .align_y(Alignment::Center)
        .style(move |_| container::Style {
            background: Some(rgb(if busy { FOOTER_BG } else { CARD }).into()),
            text_color: Some(rgb(if busy { OFF_GRAY } else { TEXT })),
            border: Border {
                color: rgb(if busy { FOOTER_LINE } else { LINE }),
                width: CARD_BORDER_WIDTH,
                radius: CONTROL_RADIUS.into(),
            },
            ..Default::default()
        });
        let device: Element<'_, Message> = if busy {
            device.into()
        } else {
            mouse_area(device)
                .on_press(Message::ToggleDeviceDropdown)
                .into()
        };
        let device_search: Element<'_, Message> = if self.app.device_dropdown_open {
            if !self.app.devices.is_empty() {
                let mut options = column![].spacing(DEVICE_OPTION_GAP);
                for device in &self.app.devices {
                    let udid = device.udid.clone();
                    let display_udid = truncate_device_option_text(&device.udid);
                    let selected = self.app.is_selected_device(&device.udid);
                    let description = truncate_device_option_text(&format!(
                        "{}：{} · {}",
                        device.name, device.model, device.connection
                    ));
                    let mark = if selected { "✓" } else { "" };
                    let option = container(
                        row![
                            device_icon(device.kind_icon, DEVICE_LIST_ICON_SIZE),
                            column![
                                label(description, SMALL_SIZE)
                                    .width(Fill)
                                    .wrapping(text::Wrapping::None),
                                label(display_udid, SMALL_SIZE)
                                    .color(rgb(MUTED))
                                    .width(Fill)
                                    .wrapping(text::Wrapping::None),
                            ]
                            .spacing(2.0)
                            .width(Fill),
                            container(hint(mark))
                                .width(DEVICE_OPTION_MARK_WIDTH)
                                .align_x(Alignment::End),
                        ]
                        .spacing(DEVICE_OPTION_ICON_GAP)
                        .align_y(Alignment::Center),
                    )
                    .padding([6.0, DEVICE_OPTION_PAD_X])
                    .width(Fill)
                    .height(DEVICE_OPTION_HEIGHT);
                    let option = if selected {
                        option.style(|_| container::Style {
                            background: Some(rgb(DROP_HOVER_BG).into()),
                            border: Border {
                                radius: (CONTROL_RADIUS - 2.0).into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                    } else {
                        option
                    };
                    options =
                        options.push(mouse_area(option).on_press(Message::SelectDevice(udid)));
                }
                let visible_options = self.app.devices.len().min(MAX_VISIBLE_DEVICE_OPTIONS);
                let height = visible_options as f32 * DEVICE_OPTION_HEIGHT
                    + visible_options.saturating_sub(1) as f32 * DEVICE_OPTION_GAP;
                container(scrollable(options).height(height).direction(
                    scrollable::Direction::Vertical(scrollable::Scrollbar::hidden()),
                ))
                .padding(DEVICE_DROPDOWN_PADDING)
                .width(Fill)
                .style(|_| card_style(LINE))
                .into()
            } else {
                let unavailable = self.app.device_search_error.is_some()
                    || self
                        .app
                        .snapshot
                        .as_ref()
                        .is_some_and(|snapshot| !snapshot.usbmuxd_reachable);
                let searching = !self.app.device_list_loaded;
                let title = if unavailable {
                    copy::DEVICE_SEARCH_UNAVAILABLE
                } else if searching {
                    copy::DEVICE_SEARCHING
                } else {
                    copy::DEVICE_WAITING
                };
                let message = if unavailable {
                    self.app
                        .device_search_error
                        .as_deref()
                        .unwrap_or(copy::DEVICE_SEARCH_ERROR)
                } else {
                    copy::DEVICE_SEARCH_HINT
                };
                let indicator: Element<'_, Message> = if unavailable {
                    Space::new().width(SPINNER_SIZE).height(SPINNER_SIZE).into()
                } else {
                    spinner(self.spin, MUTED, SPINNER_SIZE)
                };
                let indicator: Element<'_, Message> =
                    container(indicator).padding([0.0, SPINNER_PAD_X]).into();
                container(
                    row![
                        indicator,
                        column![
                            label(title, FONT_SIZE),
                            label(message, SMALL_SIZE).color(rgb(MUTED)),
                        ]
                        .spacing(2.0),
                    ]
                    .spacing(DEVICE_OPTION_ICON_GAP)
                    .align_y(Alignment::Center),
                )
                .padding([SELECT_PAD_X, SELECT_PAD_X])
                .width(Fill)
                .height(68.0)
                .style(|_| search_status_style())
                .into()
            }
        } else {
            Space::new().height(0).into()
        };

        let drop: Element<'_, Message> = if self.app.screen == Screen::IpaPreview {
            self.ipa_file_card()
        } else {
            let drop_text = if on {
                if let Some(error) = self.app.ipa_error.as_deref() {
                    column![label(error, FONT_SIZE).color(rgb(DANGER))]
                } else {
                    copy::DROP_IPA.lines().fold(column![], |col, line| {
                        col.push(label(line, FONT_SIZE).color(rgb(MUTED)))
                    })
                }
            } else {
                [copy::ACCOUNT_DISCONNECTED, copy::CLICK_TO_CONNECT]
                    .into_iter()
                    .fold(column![], |col, line| {
                        col.push(label(line, FONT_SIZE).color(rgb(MUTED)))
                    })
            };
            let drop_highlighted =
                on && !self.app.busy && self.file_hovered && !self.app.device_dropdown_open;
            let drop: Element<'_, Message> = stack![
                canvas(DashedBox {
                    highlighted: drop_highlighted,
                })
                .width(Fill)
                .height(Fill),
                container(drop_text.align_x(Alignment::Center))
                    .padding(DROP_PAD + DROP_BORDER_WIDTH)
                    .center(Fill),
            ]
            .width(Fill)
            .height(Fill)
            .into();
            if on && !self.app.device_dropdown_open {
                mouse_area(drop).on_press(Message::ChooseIpa).into()
            } else if on || self.app.device_dropdown_open {
                drop
            } else {
                mouse_area(drop).on_press(Message::OpenWizard).into()
            }
        };

        let entry = mouse_area(
            row![
                emoji(copy::ACCOUNT_ICON, SMALL_SIZE),
                label(self.app.account_footer(), SMALL_SIZE).color(rgb(MUTED)),
            ]
            .spacing(FOOTER_GAP)
            .align_y(Alignment::Center),
        )
        .on_press(if self.app.account_on() {
            Message::ClickOn
        } else {
            Message::OpenWizard
        });

        let show_sign_button = self
            .app
            .ipa_inspection
            .as_ref()
            .is_some_and(|inspection| !inspection.signed);
        let show_install_button = self.app.can_install_ipa();
        let controls = column![toggle, device, drop].spacing(GAP).width(Fill);
        let mut preview_content = column![controls].width(Fill).height(Fill);
        if self.app.sign_error.is_some() {
            preview_content = preview_content
                .push(Space::new().height(GAP))
                .push(self.sign_error());
        }
        if self.app.install_error.is_some() {
            preview_content = preview_content
                .push(Space::new().height(GAP))
                .push(error_text(
                    self.app.install_error.clone().unwrap_or_default(),
                ));
        }
        if self.app.installing {
            preview_content = preview_content
                .push(Space::new().height(GAP))
                .push(self.install_progress_view());
        } else if show_sign_button {
            preview_content = preview_content
                .push(Space::new().height(GAP))
                .push(sign_ipa_button(
                    self.app.signing,
                    self.app.can_sign_ipa(),
                    self.spin,
                ));
        } else if show_install_button {
            preview_content = preview_content
                .push(Space::new().height(GAP))
                .push(install_ipa_button(self.app.can_install_ipa()));
        }
        let is_preview = self.app.screen == Screen::IpaPreview;
        if is_preview {
            // 8px breathing room above the footer: below the action button
            // when one is shown, otherwise below the preview controls.
            preview_content = preview_content.push(Space::new().height(8.0));
        }
        let bottom_pad = if is_preview { 0.0 } else { CONTENT_PAD_Y };
        let mut home_content: Element<'_, Message> = container(preview_content)
            .padding(Padding {
                top: CONTENT_PAD_Y,
                right: CONTENT_PAD_X,
                bottom: bottom_pad,
                left: CONTENT_PAD_X,
            })
            .width(Fill)
            .height(Fill)
            .into();
        if self.app.device_dropdown_open {
            let overlay = container(device_search)
                .width(Fill)
                .height(Fill)
                .align_y(Alignment::Start)
                .padding(Padding {
                    top: CONTENT_PAD_Y + TOGGLE_HEIGHT + GAP + CONTROL_HEIGHT + GAP,
                    right: CONTENT_PAD_X,
                    bottom: 0.0,
                    left: CONTENT_PAD_X,
                });
            home_content = stack![home_content, overlay]
                .width(Fill)
                .height(Fill)
                .into();
        }
        column![home_content, footer_bar(Some(entry.into()))]
            .height(Fill)
            .into()
    }

    fn sign_error(&self) -> Element<'_, Message> {
        text_editor(&self.sign_error_content)
            .size(SMALL_SIZE)
            .line_height(LINE_HEIGHT)
            .padding(0.0)
            .wrapping(text::Wrapping::Word)
            .key_binding(|press| {
                if matches!(press.status, text_editor::Status::Focused { .. })
                    && press.modifiers.control()
                    && press.key.to_latin(press.physical_key) == Some('c')
                {
                    Some(text_editor::Binding::Copy)
                } else {
                    text_editor::Binding::from_key_press(press)
                }
            })
            .style(|_, _| text_editor::Style {
                background: iced::Background::Color(Color::TRANSPARENT),
                border: Border::default(),
                placeholder: rgb(DANGER),
                value: rgb(DANGER),
                selection: rgb(0xf5c2c7),
            })
            .on_action(Message::SignErrorTextAction)
            .into()
    }

    fn install_progress_view(&self) -> Element<'_, Message> {
        use crate::common::install::InstallProgress;

        let percent = match self.app.install_progress {
            Some(InstallProgress::Percent(p)) => Some(p),
            _ => None,
        };
        let track_width = WINDOW_WIDTH - CONTENT_PAD_X * 2.0 - 40.0;
        let row = match percent {
            Some(p) => {
                let fill_width = track_width * (p as f32 / 100.0);
                let fill = container(Space::new())
                    .width(::iced::Length::Fixed(fill_width))
                    .height(4.0)
                    .style(|_| container::Style {
                        background: Some(rgb(CHROME).into()),
                        ..Default::default()
                    });
                let track = container(fill)
                    .width(Fill)
                    .height(4.0)
                    .style(|_| container::Style {
                        background: Some(rgb(LINE).into()),
                        border: Border {
                            radius: 2.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                row![
                    track,
                    label(format!("{}%", p), SMALL_SIZE).color(rgb(MUTED)),
                ]
                .spacing(8.0)
                .align_y(Alignment::Center)
                .width(Fill)
                .into()
            }
            None => container(
                row![
                    spinner(self.spin, MUTED, SMALL_SIZE),
                    label("Preparing…", SMALL_SIZE).color(rgb(MUTED)),
                ]
                .spacing(8.0)
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .into(),
        };
        row
    }

    fn install_success_view(&self) -> Element<'_, Message> {
        let entry = mouse_area(
            row![
                emoji(copy::ACCOUNT_ICON, SMALL_SIZE),
                label(self.app.account_footer(), SMALL_SIZE).color(rgb(MUTED)),
            ]
            .spacing(FOOTER_GAP)
            .align_y(Alignment::Center),
        )
        .on_press(if self.app.account_on() {
            Message::ClickOn
        } else {
            Message::OpenWizard
        });
        let dismiss_content = column![
            emoji("✅", 48.0),
            label(copy::INSTALL_SUCCESS, FONT_SIZE)
                .font(weight(Weight::Semibold))
                .color(rgb(SUCCESS)),
        ]
        .spacing(GAP)
        .align_x(Alignment::Center)
        .width(Fill);
        let dismiss_area = mouse_area(
            container(dismiss_content)
                .width(Fill)
                .height(Fill)
                .align_y(Alignment::Center),
        )
        .on_press(Message::DismissInstallSuccess)
        .interaction(mouse::Interaction::Pointer);
        column![dismiss_area, footer_bar(Some(entry.into()))]
            .height(Fill)
            .into()
    }

    fn ipa_file_card(&self) -> Element<'_, Message> {
        let file_name = self
            .app
            .selected_ipa
            .as_ref()
            .and_then(|path| path.file_name().or(Some(path.as_os_str())))
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "IPA file".into());
        let path = self
            .app
            .selected_ipa
            .as_ref()
            .map(|path| {
                truncate_path_head(
                    path,
                    WINDOW_WIDTH
                        - CONTENT_PAD_X * 2.0
                        - IPA_CARD_PADDING * 2.0
                        - CARD_BORDER_WIDTH * 2.0,
                    SMALL_SIZE,
                )
            })
            .unwrap_or_default();
        let size = self
            .app
            .ipa_inspection
            .as_ref()
            .map(|inspection| format_file_size(inspection.size_bytes))
            .unwrap_or_else(|| "—".into());
        let metadata = row![
            label(size, SMALL_SIZE).color(rgb(MUTED)),
            Space::new().width(Fill),
        ];
        let metadata = if let Some(inspection) = &self.app.ipa_inspection {
            let (status, color) = if inspection.signed {
                ("Signed", SUCCESS)
            } else {
                ("Unsigned", MUTED)
            };
            metadata.push(
                label(status, SMALL_SIZE)
                    .font(weight(Weight::Semibold))
                    .color(rgb(color)),
            )
        } else {
            metadata
        };
        let inspection_error: Option<Element<'_, Message>> =
            self.app.ipa_error.as_deref().map(|error| {
                label(error, SMALL_SIZE)
                    .color(rgb(DANGER))
                    .width(Fill)
                    .into()
            });
        let clear_icon = container(icon_with_color(
            icons::X,
            SMALL_SIZE,
            if self.app.busy { OFF_GRAY } else { MUTED },
        ))
        .width(20.0)
        .height(20.0)
        .center_x(20.0)
        .center_y(20.0);
        let clear_button: Element<'_, Message> = if self.app.selected_ipa.is_some()
            && !self.app.device_dropdown_open
            && !self.app.busy
        {
            mouse_area(clear_icon).on_press(Message::ClearIpa).into()
        } else if self.app.selected_ipa.is_some() {
            clear_icon.into()
        } else {
            Space::new().width(0).into()
        };
        let choose_another: Element<'_, Message> = if self.app.device_dropdown_open || self.app.busy
        {
            label("Choose another IPA", SMALL_SIZE)
                .color(rgb(if self.app.busy { OFF_GRAY } else { MUTED }))
                .into()
        } else {
            mouse_area(label("Choose another IPA", SMALL_SIZE).color(rgb(LINK)))
                .on_press(Message::ChooseIpa)
                .into()
        };

        let mut card_content = column![
            row![
                label(file_name, FONT_SIZE)
                    .font(weight(Weight::Semibold))
                    .color(rgb(if self.app.signing { OFF_GRAY } else { TEXT }))
                    .width(Fill)
                    .wrapping(text::Wrapping::None),
                clear_button,
            ]
            .align_y(Alignment::Center),
            Space::new().height(2.0),
            label(path, SMALL_SIZE)
                .color(rgb(MUTED))
                .width(Fill)
                .wrapping(text::Wrapping::None),
            Space::new().height(8.0),
            metadata.width(Fill).align_y(Alignment::Center),
        ];
        if let Some(error) = inspection_error {
            card_content = card_content.push(Space::new().height(6.0)).push(error);
        }
        card_content = card_content
            .push(Space::new().height(8.0))
            .push(choose_another);

        container(card_content.width(Fill))
            .padding(IPA_CARD_PADDING)
            .width(Fill)
            .align_y(Alignment::Start)
            .style(|_| card_style(LINE))
            .into()
    }

    fn doctor(&self) -> Element<'_, Message> {
        let mut rows = column![]
            .spacing(GAP)
            .padding([CONTENT_PAD_Y, CONTENT_PAD_X]);

        // Header with title and Back button
        rows = rows.push(
            row![
                label("Info", TITLE_SIZE).font(weight(Weight::Bold)),
                Space::new().width(Fill),
                mouse_area(label(copy::BACK, SMALL_SIZE).color(rgb(LINK)),)
                    .on_press(Message::BackFromMenuPage)
                    .interaction(mouse::Interaction::Pointer),
            ]
            .align_y(Alignment::Center),
        );

        if let Some(snapshot) = &self.app.snapshot {
            rows = rows.push(
                text_editor(&self.doctor_content)
                    .height(Fill)
                    .size(SMALL_SIZE)
                    .padding(0.0)
                    .highlight_with::<InfoHighlighter>((), |_, _| iced_text::highlighter::Format {
                        color: Some(rgb(MUTED)),
                        font: None,
                    })
                    .style(|_, _| text_editor::Style {
                        background: iced::Background::Color(Color::TRANSPARENT),
                        border: Border::default(),
                        placeholder: rgb(MUTED),
                        value: rgb(TEXT),
                        selection: rgb(DROP_HOVER_BG),
                    })
                    .on_action(Message::DoctorTextAction),
            );
            // Copy button at bottom left, aligned with content padding
            rows = rows.push(
                row![
                    mouse_area(icon_with_color(
                        icons::COPY,
                        SMALL_SIZE,
                        if self.doctor_copied { SUCCESS } else { MUTED },
                    ))
                    .on_press(Message::CopyDoctor(doctor_report(snapshot)))
                    .interaction(mouse::Interaction::Pointer),
                    Space::new().width(Fill),
                ]
                .align_y(Alignment::Center),
            );
        } else {
            rows = rows.push(hint(if self.app.loading {
                "Loading…"
            } else {
                copy::LOAD_ERROR
            }));
        }
        rows.height(Fill).into()
    }

    fn menu_dropdown(&self) -> Element<'_, Message> {
        container(
            column![
                menu_item(
                    copy::MENU_DOCKER,
                    Message::OpenDocker,
                    self.app.menu_doctor_enabled(),
                ),
                menu_item(
                    copy::MENU_CERTS,
                    Message::OpenCerts,
                    self.app.menu_certs_enabled(),
                ),
                menu_item(copy::MENU_LOGS, Message::OpenLogs, true),
                menu_item(
                    copy::MENU_ABOUT,
                    Message::OpenAbout,
                    self.app.menu_about_enabled(),
                ),
            ]
            .spacing(2.0)
            .padding(4.0),
        )
        .width(Fill)
        .style(|_| container::Style {
            background: Some(rgb(SOFT_BLACK).into()),
            text_color: Some(rgb(WHITE)),
            border: Border {
                color: rgb(MENU_BORDER),
                width: MENU_BORDER_WIDTH,
                radius: MENU_RADIUS.into(),
            },
            ..Default::default()
        })
        .into()
    }

    fn about(&self) -> Element<'_, Message> {
        column![
            text_editor(&self.about_content)
                .size(SMALL_SIZE)
                .padding(0.0)
                .wrapping(text::Wrapping::Word)
                .highlight_with::<AboutHighlighter>((), |highlight, _| {
                    match highlight {
                        AboutHighlight::Title => iced_text::highlighter::Format {
                            color: Some(rgb(TEXT)),
                            font: Some(weight(Weight::Bold)),
                        },
                        AboutHighlight::Muted => iced_text::highlighter::Format {
                            color: Some(rgb(MUTED)),
                            font: None,
                        },
                    }
                })
                .style(|_, _| text_editor::Style {
                    background: iced::Background::Color(Color::TRANSPARENT),
                    border: Border::default(),
                    placeholder: rgb(MUTED),
                    value: rgb(TEXT),
                    selection: rgb(DROP_HOVER_BG),
                })
                .on_action(Message::AboutTextAction),
            Space::new().height(Fill).width(Fill),
            row![mouse_area(label(copy::BACK, SMALL_SIZE).color(rgb(LINK)))
                .on_press(Message::BackFromMenuPage)
                .interaction(mouse::Interaction::Pointer)]
            .align_y(Alignment::Center),
        ]
        .spacing(GAP)
        .padding([CONTENT_PAD_Y, CONTENT_PAD_X])
        .height(Fill)
        .into()
    }

    fn certs(&self) -> Element<'_, Message> {
        let mut body = column![]
            .width(Fill)
            .spacing(GAP)
            .padding([CONTENT_PAD_Y, CONTENT_PAD_X]);

        // Header with back button
        body = body.push(
            row![
                label(copy::CERTS_TITLE, TITLE_SIZE).font(weight(Weight::Bold)),
                Space::new().width(Fill),
                mouse_area(label(copy::BACK, SMALL_SIZE).color(rgb(LINK)),)
                    .on_press(Message::BackFromMenuPage)
                    .interaction(mouse::Interaction::Pointer),
            ]
            .align_y(Alignment::Center),
        );

        if !self.app.account_on() {
            body = body.push(hint(copy::CERTS_CONNECT_HINT));
        } else if self.app.certs_loading {
            body = body.push(
                row![
                    spinner(self.spin, MUTED, SMALL_SIZE),
                    hint(copy::CERTS_LOADING),
                ]
                .spacing(8.0)
                .align_y(Alignment::Center),
            );
        } else if let Some(error) = &self.app.certs_error {
            body = body.push(error_text(error.clone()));
        } else if self.app.certs.is_empty() && self.app.certs_loaded {
            body = body.push(hint(copy::CERTS_EMPTY));
        } else {
            for (index, cert) in self.app.certs.iter().enumerate() {
                let local_mark = if cert.is_local { " ●" } else { "" };
                let card_text = format!(
                    "{}{}\n{}: {}\nMachine: {}\nSerial: {}",
                    cert.name,
                    local_mark,
                    copy::CERTS_TEAM,
                    cert.team_name,
                    cert.machine_name,
                    cert.serial_number
                );
                let copied = self.cert_copied == Some(index);
                let revoking_this = self.app.revoking && self.app.revoke_confirm == Some(index);
                let card = container(
                    column![
                        scrollable(
                            label(card_text.clone(), SMALL_SIZE).wrapping(text::Wrapping::None),
                        )
                        .direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::hidden(),
                        )),
                        row![
                            mouse_area(icon_with_color(
                                icons::COPY,
                                SMALL_SIZE,
                                if copied { SUCCESS } else { MUTED },
                            ))
                            .on_press(Message::CopyCert(index, card_text.clone()))
                            .interaction(mouse::Interaction::Pointer),
                            Space::new().width(Fill),
                            {
                                let revoke_label = label(copy::CERTS_REVOKE, SMALL_SIZE).color(
                                    rgb(if revoking_this || self.app.revoking {
                                        OFF_GRAY
                                    } else {
                                        DANGER
                                    }),
                                );
                                let revoke_element: Element<'_, Message> =
                                    if revoking_this || self.app.revoking {
                                        revoke_label.into()
                                    } else {
                                        mouse_area(revoke_label)
                                            .on_press(Message::RequestRevoke(index))
                                            .interaction(mouse::Interaction::Pointer)
                                            .into()
                                    };
                                revoke_element
                            },
                        ]
                        .align_y(Alignment::Center),
                    ]
                    .width(Fill)
                    .spacing(4.0),
                )
                .width(Fill)
                .padding(8.0)
                .style(|_| container::Style {
                    background: Some(rgb(CARD).into()),
                    border: Border {
                        color: rgb(LINE),
                        width: CARD_BORDER_WIDTH,
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                });
                body = body.push(card);
            }
        }
        body.height(Fill).into()
    }

    fn revoke_confirm_dialog(
        &self,
        cert: &muxdrome_core::CertificateInfo,
        index: usize,
    ) -> Element<'_, Message> {
        let revoking = self.app.revoking;
        let serial_text = format!("Serial: {}", cert.serial_number);
        let copied = self.cert_copied == Some(index);
        let dialog_card = container(
            column![
                label(copy::CERTS_REVOKE_CONFIRM_TITLE, TITLE_SIZE).font(weight(Weight::Bold)),
                hint(copy::CERTS_REVOKE_CONFIRM_HINT),
                row![
                    scrollable(
                        label(serial_text.clone(), SMALL_SIZE)
                            .wrapping(text::Wrapping::None)
                            .color(rgb(MUTED)),
                    )
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::hidden(),
                    ))
                    .width(Fill),
                    mouse_area(icon_with_color(
                        icons::COPY,
                        SMALL_SIZE,
                        if copied { SUCCESS } else { MUTED },
                    ))
                    .on_press(Message::CopyCert(index, serial_text.clone()))
                    .interaction(mouse::Interaction::Pointer),
                ]
                .spacing(4.0)
                .align_y(Alignment::Center),
                Space::new().height(8.0),
                row![
                    btn(
                        if revoking {
                            copy::CERTS_REVOKING
                        } else {
                            copy::CERTS_REVOKE
                        },
                        Tone::Primary,
                        if revoking {
                            None
                        } else {
                            Some(Message::ConfirmRevoke)
                        },
                    )
                    .width(Fill),
                    btn(
                        copy::CANCEL,
                        Tone::Secondary,
                        if revoking {
                            None
                        } else {
                            Some(Message::CancelRevoke)
                        },
                    )
                    .width(Fill),
                ]
                .spacing(GAP),
            ]
            .spacing(GAP),
        )
        .width(200.0)
        .padding(12.0)
        .style(|_| container::Style {
            background: Some(rgb(CARD).into()),
            border: Border {
                color: rgb(LINE),
                width: 1.0,
                radius: CONTROL_RADIUS.into(),
            },
            ..Default::default()
        });
        container(dialog_card)
            .width(Fill)
            .height(Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(|_| container::Style {
                background: Some(rgb(SOFT_BLACK).scale_alpha(0.4).into()),
                ..Default::default()
            })
            .into()
    }

    fn confirm(&self) -> Element<'_, Message> {
        let busy = self.app.busy;
        column![
            column![
                label(copy::DISCONNECT_TITLE, TITLE_SIZE).font(weight(Weight::Bold)),
                hint(copy::DISCONNECT_HINT),
            ]
            .spacing(SHEET_GAP),
            Space::new().height(Fill).width(Fill),
            column![
                btn(
                    copy::DISCONNECT,
                    Tone::Primary,
                    (!busy).then_some(Message::Disconnect)
                )
                .width(Fill),
                btn(
                    copy::CANCEL,
                    Tone::Secondary,
                    (!busy).then_some(Message::CancelDisconnect)
                )
                .width(Fill),
            ]
            .spacing(GAP),
        ]
        .spacing(0)
        .padding(Padding {
            top: SHEET_PAD_TOP,
            right: SHEET_PAD_X,
            bottom: SHEET_PAD_BOTTOM,
            left: SHEET_PAD_X,
        })
        .height(Fill)
        .into()
    }

    fn login(&self) -> Element<'_, Message> {
        let connecting = self.app.login_connecting();
        let signing = self.app.signing;
        let status: Element<'_, Message> = if connecting {
            hint(copy::CONNECTING).into()
        } else if let Some(error) = &self.app.error {
            error_text(error).into()
        } else if signing {
            hint(copy::SIGN_PASSWORD_HINT).into()
        } else {
            hint(copy::PASSWORD_SAVED).into()
        };
        let email = if signing {
            field_input("name@example.com", &self.email).into()
        } else {
            field_input("name@example.com", &self.email)
                .on_input(Message::EmailChanged)
                .into()
        };
        form_shell(
            copy::CONNECT_TITLE,
            column![
                labeled(copy::APPLE_ID, email),
                labeled(
                    copy::PASSWORD,
                    password_field(&self.password, self.password_visible).into(),
                ),
                status,
            ]
            .spacing(GAP)
            .into(),
            row![
                btn(
                    copy::BACK,
                    Tone::Secondary,
                    (!connecting).then_some(Message::Back),
                )
                .width(BACK_BUTTON_WIDTH),
                btn(
                    if connecting {
                        copy::CONNECTING
                    } else if signing {
                        copy::SUBMIT
                    } else {
                        copy::LOGIN
                    },
                    Tone::Primary,
                    (!connecting).then_some(Message::Login)
                )
                .width(Fill),
            ]
            .spacing(GAP)
            .into(),
        )
    }

    fn anisette(&self) -> Element<'_, Message> {
        let suggestions = match &self.app.prompt {
            Some(Prompt::Anisette { suggestions, .. }) => suggestions.clone(),
            _ => muxdrome_core::suggested_anisette_urls()
                .iter()
                .map(|url| (*url).to_string())
                .collect(),
        };
        let locked = self.app.anisette_checking() || self.app.anisette_adding();
        let mut extras = column![].spacing(PRESET_GAP);
        for url in &self.app.anisette_extras {
            extras = extras.push(self.anisette_row(url, true, locked));
        }
        let mut presets = column![].spacing(PRESET_GAP);
        for url in &suggestions {
            presets = presets.push(self.anisette_row(url, false, locked));
        }
        let status: Element<'_, Message> = match &self.app.error {
            Some(error) => error_text(error).into(),
            None => hint(copy::ANISETTE_HINT).into(),
        };
        let mut url_field: Element<'_, Message> = if locked {
            field_input("https://…", &self.anisette).into()
        } else {
            field_input("https://…", &self.anisette)
                .on_input(Message::AnisetteChanged)
                .into()
        };
        url_field = row![
            url_field,
            btn(
                copy::ADD,
                Tone::Secondary,
                (!locked).then_some(Message::AddAnisette)
            )
            .width(52.0),
        ]
        .spacing(GAP)
        .into();
        let mut body = column![status, labeled(copy::URL, url_field)].spacing(GAP);
        if !self.app.anisette_extras.is_empty() {
            body = body.push(labeled(copy::EXTRAS, extras.into()));
        }
        body = body.push(labeled(copy::SUGGESTED, presets.into()));
        form_shell(
            copy::ANISETTE_TITLE,
            body.into(),
            anisette_continue(
                self.app.anisette_checking(),
                !self.app.anisette_adding(),
                self.spin,
            ),
        )
    }

    fn anisette_row(&self, url: &str, extra: bool, locked: bool) -> Element<'_, Message> {
        let text = label(copy::anisette_host(url), SMALL_SIZE).line_height(PRESET_LINE_HEIGHT);
        let mark: Element<'_, Message> = match self.app.anisette_check(url) {
            Some(true) => emoji(copy::ANISETTE_OK, SMALL_SIZE).into(),
            Some(false) => emoji(copy::ANISETTE_FAIL, SMALL_SIZE).into(),
            None => spinner(self.spin, MUTED, SMALL_SIZE),
        };
        let mut content = row![text.width(Fill), mark]
            .spacing(SELECT_GAP)
            .align_y(Alignment::Center);
        if extra && !locked {
            content = content.push(
                mouse_area(label(copy::REMOVE, SMALL_SIZE).color(rgb(MUTED)))
                    .on_press(Message::RemoveAnisette(url.to_string())),
            );
        }
        preset_button(content.into(), [PRESET_PAD_Y, PRESET_PAD_X], false).into()
    }

    fn two_factor(&self) -> Element<'_, Message> {
        let params = match &self.app.prompt {
            Some(Prompt::TwoFactor { params }) => Some(params.clone()),
            _ => None,
        };
        let mut body = column![
            hint(self.app.two_factor_wait_text()),
            labeled(
                copy::CODE,
                field_input(copy::CODE_PLACEHOLDER, &self.code)
                    .on_input(Message::CodeChanged)
                    .into(),
            ),
        ]
        .spacing(GAP);
        if let Some(error) = &self.app.error {
            body = body.push(error_text(error));
        }
        if self.app.show_need_another_way() {
            body = body.push(
                mouse_area(label(copy::NEED_ANOTHER_WAY, LINK_SIZE).color(rgb(LINK)))
                    .on_press(Message::NeedAnotherWay),
            );
        }
        if self.app.two_factor_methods {
            let mut methods = column![].spacing(GAP);
            if let Some(params) = params.as_ref() {
                if params.can_send_devices {
                    methods = methods.push(
                        card_button(
                            label(copy::SEND_TO_DEVICES, SMALL_SIZE),
                            [METHOD_PAD_Y, PRESET_PAD_X],
                            false,
                        )
                        .on_press(Message::TwoFactor(TwoFactorAction::Devices)),
                    );
                }
                for (id, number) in &params.numbers {
                    methods = methods.push(
                        card_button(
                            label(copy::sms_label(number), SMALL_SIZE),
                            [METHOD_PAD_Y, PRESET_PAD_X],
                            false,
                        )
                        .on_press(Message::TwoFactor(TwoFactorAction::Sms(*id))),
                    );
                }
            }
            body = body.push(labeled(copy::SEND_ANOTHER_WAY, methods.into()));
        }
        let row_btn = |title: &'static str, tone: Tone, action: TwoFactorAction| {
            btn_sized(
                title,
                tone,
                Some(Message::TwoFactor(action)),
                ROW_BUTTON_SIZE,
                font_set().button,
            )
            .width(Fill)
        };
        form_shell(
            copy::TWO_FACTOR_TITLE,
            body.into(),
            row![
                row_btn(copy::SUBMIT, Tone::Primary, TwoFactorAction::Submit),
                row_btn(copy::RESEND, Tone::Secondary, TwoFactorAction::Resend),
                row_btn(copy::CANCEL, Tone::Secondary, TwoFactorAction::Abort),
            ]
            .spacing(ROW_BUTTON_GAP)
            .into(),
        )
    }
}

fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn weight(weight: Weight) -> Font {
    Font {
        weight,
        ..font_set().text
    }
}

fn label<'a>(content: impl text::IntoFragment<'a>, size: f32) -> text::Text<'a> {
    text(content).size(size).line_height(LINE_HEIGHT)
}

fn log_line_shaping(text: &str) -> Shaping {
    if text.bytes().any(|b| b > 127) {
        Shaping::Advanced
    } else {
        Shaping::Basic
    }
}

fn emoji<'a>(glyph: &'static str, size: f32) -> text::Text<'a> {
    label(glyph, size).shaping(Shaping::Advanced)
}

fn device_icon(kind: &'static str, size: f32) -> Element<'static, Message> {
    if kind == "iPad" {
        icon(icons::IPAD, size)
    } else {
        emoji(kind, size).into()
    }
}

fn hint<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    label(content, SMALL_SIZE).color(rgb(MUTED))
}

fn field_label(content: &'static str) -> Element<'static, Message> {
    container(hint(content).line_height(FIELD_LABEL_LINE_HEIGHT))
        .padding(Padding {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: FIELD_LABEL_PAD_X,
        })
        .into()
}

fn labeled<'a>(content: &'static str, control: Element<'a, Message>) -> Element<'a, Message> {
    column![field_label(content), control]
        .spacing(FIELD_LABEL_GAP)
        .into()
}

fn error_text<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    label(content, ERROR_SIZE).color(rgb(DANGER))
}

fn bar_button<'a>(icon: &'static [u8], align_x: Alignment) -> Element<'a, Message> {
    container(icon_with_color(icon, BAR_ICON_SIZE, WHITE))
        .width(BAR_BUTTON_WIDTH)
        .height(BAR_HEIGHT)
        .align_x(align_x)
        .align_y(Alignment::Center)
        .into()
}

fn menu_edge(color: u32) -> container::Style {
    container::Style {
        background: Some(rgb(color).into()),
        ..Default::default()
    }
}

fn hamburger_button(open: bool, interactive: bool) -> Element<'static, Message> {
    let edge = if open { MENU_BORDER } else { SOFT_BLACK };
    let icon = container(icon_with_color(icons::MENU, BAR_ICON_SIZE, WHITE))
        .width(Fill)
        .height(Fill)
        .padding(Padding {
            top: MENU_ICON_PAD_TOP,
            ..Padding::default()
        })
        .align_x(Alignment::Center)
        .align_y(Alignment::Start);
    let w = MENU_BORDER_WIDTH;
    let chrome = column![
        container(Space::new().width(Fill).height(w))
            .width(Fill)
            .height(w)
            .style(move |_| menu_edge(edge)),
        row![
            container(Space::new().width(w).height(Fill))
                .width(w)
                .height(Fill)
                .style(move |_| menu_edge(edge)),
            icon,
            column![
                container(Space::new().width(w).height(Fill))
                    .width(w)
                    .height(Fill)
                    .style(move |_| menu_edge(edge)),
                container(Space::new().width(w).height(MENU_RIGHT_CAP))
                    .width(w)
                    .height(MENU_RIGHT_CAP)
                    .style(|_| menu_edge(SOFT_BLACK)),
            ]
            .width(w),
        ]
        .height(Fill),
    ];
    let button = container(chrome)
        .width(MENU_BUTTON_SIZE)
        .height(MENU_BUTTON_SIZE)
        .style(|_| container::Style {
            background: Some(rgb(SOFT_BLACK).into()),
            ..Default::default()
        });
    if interactive {
        mouse_area(button).on_press(Message::ToggleMenu).into()
    } else {
        button.into()
    }
}

fn log_context_overlay(point: Point, show_copy: bool) -> Element<'static, Message> {
    let mut items = column![].spacing(2.0).padding(4.0);
    if show_copy {
        items = items.push(log_context_item(
            icons::COPY,
            copy::LOGS_COPY,
            Message::CopyLogLine,
        ));
    }
    items = items.push(log_context_item(
        icons::TRASH,
        copy::LOGS_CLEAR,
        Message::ClearLogs,
    ));
    let panel = container(items).width(120.0).style(|_| container::Style {
        background: Some(rgb(CARD).into()),
        text_color: Some(rgb(TEXT)),
        border: Border {
            color: rgb(LINE),
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    });
    column![
        dismiss_log_context_space(Fill, point.y.max(0.0)),
        row![
            dismiss_log_context_space(point.x.max(0.0), Fill),
            panel,
            dismiss_log_context_space(Fill, Fill),
        ]
        .align_y(Alignment::Start),
        dismiss_log_context_space(Fill, Fill),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

fn dismiss_log_context_space<'a>(
    width: impl Into<iced::Length>,
    height: impl Into<iced::Length>,
) -> Element<'a, Message> {
    mouse_area(Space::new().width(width).height(height))
        .on_press(Message::CloseLogContext)
        .on_right_press(Message::CloseLogContext)
        .into()
}

fn log_context_item(
    icon: &'static [u8],
    label_text: &'static str,
    message: Message,
) -> Element<'static, Message> {
    button(
        container(
            row![
                icon_with_color(icon, 12.0, MUTED),
                label(label_text, SMALL_SIZE).color(rgb(TEXT)),
            ]
            .spacing(6.0)
            .align_y(Alignment::Center),
        )
        .width(Fill)
        .height(Fill)
        .padding(Padding {
            left: 8.0,
            right: 8.0,
            ..Padding::default()
        })
        .align_x(Alignment::Start)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .height(28.0)
    .padding(0)
    .on_press(message)
    .style(|_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: hovered.then(|| rgb(DROP_HOVER_BG).into()),
            text_color: rgb(TEXT),
            ..Default::default()
        }
    })
    .into()
}

fn menu_item(
    label_text: &'static str,
    message: Message,
    enabled: bool,
) -> Element<'static, Message> {
    let color = if enabled { WHITE } else { OFF_GRAY };
    let button = button(
        container(label(label_text, FONT_SIZE).color(rgb(color)))
            .width(Fill)
            .height(Fill)
            .padding(Padding {
                left: 8.0,
                right: 8.0,
                ..Padding::default()
            })
            .align_x(Alignment::Start)
            .align_y(Alignment::Center),
    )
    .width(Fill)
    .height(32.0)
    .padding(0)
    .style(move |_, status| {
        let hovered =
            enabled && matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: hovered.then(|| rgb(MENU_HOVER_BG).into()),
            text_color: rgb(color),
            ..Default::default()
        }
    });
    if enabled {
        button.on_press(message).into()
    } else {
        button.into()
    }
}

fn spaced_label<'a>(content: &'static str, color: u32) -> Element<'a, Message> {
    content
        .chars()
        .fold(row![].spacing(TOGGLE_LETTER_SPACING), |row, ch| {
            row.push(
                label(ch.to_string(), TOGGLE_LABEL_SIZE)
                    .font(font_set().toggle)
                    .color(rgb(color)),
            )
        })
        .into()
}

fn footer_bar<'a>(account: Option<Element<'a, Message>>) -> Element<'a, Message> {
    let line = container(Space::new().width(Fill).height(1))
        .width(Fill)
        .height(1)
        .style(|_| container::Style {
            background: Some(rgb(FOOTER_LINE).into()),
            ..Default::default()
        });
    let lead = account.unwrap_or_else(|| Space::new().into());
    let bar = container(
        row![
            container(lead).width(Fill),
            label(copy::VERSION, SMALL_SIZE).color(rgb(MUTED)),
        ]
        .spacing(FOOTER_GAP)
        .align_y(Alignment::Center),
    )
    .padding([0.0, FOOTER_PAD_X])
    .width(Fill)
    .height(FOOTER_HEIGHT - 1.0)
    .align_y(Alignment::Center)
    .style(|_| container::Style {
        background: Some(rgb(FOOTER_BG).into()),
        ..Default::default()
    });
    column![line, bar].into()
}

fn form_shell<'a>(
    title: &'static str,
    body: Element<'a, Message>,
    actions: Element<'a, Message>,
) -> Element<'a, Message> {
    column![
        column![
            label(title, TITLE_SIZE).font(weight(Weight::Bold)),
            page_scroll(body),
            actions,
        ]
        .spacing(GAP)
        .padding([CONTENT_PAD_Y, CONTENT_PAD_X])
        .height(Fill),
        footer_bar(None),
    ]
    .height(Fill)
    .into()
}

fn password_field(value: &str, visible: bool) -> Element<'_, Message> {
    stack![
        field_input("", value)
            .secure(!visible)
            .on_input(Message::PasswordChanged)
            .padding(password_padding()),
        container(
            mouse_area(
                container(icon(
                    if visible { icons::EYE_OFF } else { icons::EYE },
                    EYE_ICON_SIZE
                ))
                .width(PASSWORD_TOGGLE_WIDTH)
                .height(CONTROL_HEIGHT)
                .center_x(PASSWORD_TOGGLE_WIDTH)
                .center_y(CONTROL_HEIGHT),
            )
            .on_press(Message::TogglePasswordVisible)
            .interaction(mouse::Interaction::Pointer),
        )
        .width(Fill)
        .height(CONTROL_HEIGHT)
        .align_x(Alignment::End)
        .padding(Padding {
            right: 4.0,
            ..Padding::default()
        }),
    ]
    .into()
}

fn password_padding() -> Padding {
    let vertical = (CONTROL_HEIGHT - FONT_SIZE * LINE_HEIGHT) / 2.0;
    Padding {
        top: vertical,
        right: PASSWORD_TOGGLE_WIDTH + 6.0,
        bottom: vertical,
        left: FIELD_PAD_X + 1.0,
    }
}

fn field_input<'a>(placeholder: &'a str, value: &'a str) -> text_input::TextInput<'a, Message> {
    let vertical = (CONTROL_HEIGHT - FONT_SIZE * LINE_HEIGHT) / 2.0;
    text_input(placeholder, value)
        .size(FONT_SIZE)
        .line_height(LINE_HEIGHT)
        .padding(Padding {
            top: vertical,
            right: FIELD_PAD_X + 1.0,
            bottom: vertical,
            left: FIELD_PAD_X + 1.0,
        })
        .style(|theme, status| {
            let status = match status {
                text_input::Status::Focused { .. } => text_input::Status::Active,
                other => other,
            };
            text_input::Style {
                background: rgb(CARD).into(),
                border: Border {
                    color: rgb(LINE),
                    width: 1.0,
                    radius: CONTROL_RADIUS.into(),
                },
                placeholder: rgb(OFF_GRAY),
                value: rgb(TEXT),
                ..text_input::default(theme, status)
            }
        })
}

fn page_scroll<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    scrollable(content)
        .height(Fill)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::hidden(),
        ))
        .into()
}

#[derive(Clone, Copy)]
enum Tone {
    Primary,
    Secondary,
}

fn btn<'a>(
    title: &'static str,
    tone: Tone,
    on_press: Option<Message>,
) -> button::Button<'a, Message> {
    btn_sized(title, tone, on_press, FONT_SIZE, font_set().button)
}

fn btn_regular<'a>(
    title: &'static str,
    tone: Tone,
    on_press: Option<Message>,
) -> button::Button<'a, Message> {
    btn_sized(title, tone, on_press, FONT_SIZE, font_set().text)
}

fn btn_sized<'a>(
    title: &'static str,
    tone: Tone,
    on_press: Option<Message>,
    size: f32,
    font: Font,
) -> button::Button<'a, Message> {
    button(
        label(title, size)
            .font(font)
            .width(Fill)
            .height(Fill)
            .center(),
    )
    .height(CONTROL_HEIGHT)
    .padding(0)
    .on_press_maybe(on_press)
    .style(move |_, status| {
        let alpha = if status == button::Status::Disabled {
            DISABLED_OPACITY
        } else {
            1.0
        };
        let (bg, fg, border) = match tone {
            Tone::Primary => (CHROME, WHITE, None),
            Tone::Secondary => (CARD, TEXT, Some(LINE)),
        };
        button::Style {
            background: Some(rgb(bg).scale_alpha(alpha).into()),
            text_color: rgb(fg).scale_alpha(alpha),
            border: Border {
                color: border
                    .map(rgb)
                    .unwrap_or(Color::TRANSPARENT)
                    .scale_alpha(alpha),
                width: if border.is_some() { 1.0 } else { 0.0 },
                radius: CONTROL_RADIUS.into(),
            },
            ..Default::default()
        }
    })
}

fn card_button<'a>(
    content: text::Text<'a>,
    padding: [f32; 2],
    selected: bool,
) -> button::Button<'a, Message> {
    preset_button(content.width(Fill).into(), padding, selected)
}

fn preset_button<'a>(
    content: Element<'a, Message>,
    padding: [f32; 2],
    selected: bool,
) -> button::Button<'a, Message> {
    button(content)
        .width(Fill)
        .padding([padding[0] + 1.0, padding[1] + 1.0])
        .style(move |_, _| button::Style {
            background: Some(rgb(CARD).into()),
            text_color: rgb(TEXT),
            border: Border {
                color: rgb(if selected { CHROME } else { LINE }),
                width: 1.0,
                radius: CONTROL_RADIUS.into(),
            },
            ..Default::default()
        })
}

fn anisette_continue(checking: bool, can_submit: bool, spin: f32) -> Element<'static, Message> {
    let primary: Element<'static, Message> = if checking {
        button(
            container(
                row![
                    spinner(spin, WHITE, SPINNER_SIZE),
                    label(copy::CONTINUE, FONT_SIZE).font(font_set().button),
                ]
                .spacing(SELECT_GAP)
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .height(Fill)
            .center(Fill),
        )
        .width(Fill)
        .height(CONTROL_HEIGHT)
        .padding(0)
        .style(|_, _| button::Style {
            background: Some(rgb(CHROME).into()),
            text_color: rgb(WHITE),
            border: Border {
                radius: CONTROL_RADIUS.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
    } else {
        btn(
            copy::CONTINUE,
            Tone::Primary,
            can_submit.then_some(Message::SubmitAnisette),
        )
        .width(Fill)
        .into()
    };
    row![
        btn(copy::BACK, Tone::Secondary, Some(Message::Back)).width(BACK_BUTTON_WIDTH),
        primary,
    ]
    .spacing(GAP)
    .into()
}

fn sign_ipa_button(signing: bool, can_sign: bool, spin: f32) -> Element<'static, Message> {
    if signing {
        button(
            container(
                row![
                    spinner(spin, WHITE, SPINNER_SIZE),
                    label(copy::SIGNING, FONT_SIZE).font(font_set().text),
                ]
                .spacing(SELECT_GAP)
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .height(Fill)
            .center(Fill),
        )
        .height(CONTROL_HEIGHT)
        .padding(0)
        .style(|_, _| button::Style {
            background: Some(rgb(CHROME).into()),
            text_color: rgb(WHITE),
            border: Border {
                radius: CONTROL_RADIUS.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .width(Fill)
        .into()
    } else {
        btn_regular(copy::SIGN, Tone::Primary, can_sign.then_some(Message::Sign))
            .width(Fill)
            .into()
    }
}

fn install_ipa_button(can_install: bool) -> Element<'static, Message> {
    btn_regular(
        copy::INSTALL,
        Tone::Primary,
        can_install.then_some(Message::Install),
    )
    .width(Fill)
    .into()
}

fn icon(bytes: &'static [u8], size: f32) -> Element<'static, Message> {
    icon_with_color(bytes, size, MUTED)
}

fn icon_with_color(bytes: &'static [u8], size: f32, color: u32) -> Element<'static, Message> {
    svg(svg::Handle::from_memory(bytes))
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style {
            color: Some(rgb(color)),
        })
        .into()
}

#[derive(Clone, Copy)]
enum AboutHighlight {
    Title,
    Muted,
}

struct AboutHighlighter;

impl iced_text::Highlighter for AboutHighlighter {
    type Settings = ();
    type Highlight = AboutHighlight;
    type Iterator<'a>
        = std::vec::IntoIter<(Range<usize>, Self::Highlight)>
    where
        Self: 'a;

    fn new(_: &Self::Settings) -> Self {
        Self
    }

    fn update(&mut self, _: &Self::Settings) {}

    fn change_line(&mut self, _: usize) {}

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let highlight = if line == copy::TITLE {
            AboutHighlight::Title
        } else if line == copy::VERSION || line == copy::ABOUT_DESCRIPTION {
            AboutHighlight::Muted
        } else {
            return Vec::new().into_iter();
        };
        vec![(0..line.len(), highlight)].into_iter()
    }

    fn current_line(&self) -> usize {
        usize::MAX
    }
}

fn log_resize_overlay() -> Element<'static, Message> {
    stack![
        log_resize_hit(
            true,
            false,
            WINDOW_BORDER_TOP_WIDTH,
            Alignment::Center,
            Alignment::Start,
            crate::chrome::ResizeEdge::North,
            mouse::Interaction::ResizingVertically,
        ),
        log_resize_hit(
            true,
            false,
            WINDOW_BORDER_WIDTH,
            Alignment::Center,
            Alignment::End,
            crate::chrome::ResizeEdge::South,
            mouse::Interaction::ResizingVertically,
        ),
        log_resize_hit(
            false,
            true,
            WINDOW_BORDER_WIDTH,
            Alignment::Start,
            Alignment::Center,
            crate::chrome::ResizeEdge::West,
            mouse::Interaction::ResizingHorizontally,
        ),
        log_resize_hit(
            false,
            true,
            WINDOW_BORDER_WIDTH,
            Alignment::End,
            Alignment::Center,
            crate::chrome::ResizeEdge::East,
            mouse::Interaction::ResizingHorizontally,
        ),
        log_resize_corner(
            Alignment::Start,
            Alignment::Start,
            crate::chrome::ResizeEdge::NorthWest,
            mouse::Interaction::ResizingDiagonallyDown,
        ),
        log_resize_corner(
            Alignment::End,
            Alignment::Start,
            crate::chrome::ResizeEdge::NorthEast,
            mouse::Interaction::ResizingDiagonallyUp,
        ),
        log_resize_corner(
            Alignment::Start,
            Alignment::End,
            crate::chrome::ResizeEdge::SouthWest,
            mouse::Interaction::ResizingDiagonallyUp,
        ),
        log_resize_corner(
            Alignment::End,
            Alignment::End,
            crate::chrome::ResizeEdge::SouthEast,
            mouse::Interaction::ResizingDiagonallyDown,
        ),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

fn log_resize_hit(
    fill_width: bool,
    fill_height: bool,
    thickness: f32,
    align_x: Alignment,
    align_y: Alignment,
    edge: crate::chrome::ResizeEdge,
    interaction: mouse::Interaction,
) -> Element<'static, Message> {
    let hit = Space::new()
        .width(if fill_width { Fill } else { thickness.into() })
        .height(if fill_height { Fill } else { thickness.into() });
    container(
        mouse_area(hit)
            .on_press(Message::ResizeLogs(edge))
            .interaction(interaction),
    )
    .width(Fill)
    .height(Fill)
    .align_x(align_x)
    .align_y(align_y)
    .into()
}

fn log_resize_corner(
    align_x: Alignment,
    align_y: Alignment,
    edge: crate::chrome::ResizeEdge,
    interaction: mouse::Interaction,
) -> Element<'static, Message> {
    log_resize_hit(
        false,
        false,
        WINDOW_BORDER_WIDTH,
        align_x,
        align_y,
        edge,
        interaction,
    )
}

struct InfoHighlighter;

impl iced_text::Highlighter for InfoHighlighter {
    type Settings = ();
    type Highlight = ();
    type Iterator<'a>
        = std::vec::IntoIter<(Range<usize>, Self::Highlight)>
    where
        Self: 'a;

    fn new(_: &Self::Settings) -> Self {
        Self
    }

    fn update(&mut self, _: &Self::Settings) {}

    fn change_line(&mut self, _: usize) {}

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        line.find(':')
            .map(|colon| vec![(0..colon + 1, ())])
            .unwrap_or_default()
            .into_iter()
    }

    fn current_line(&self) -> usize {
        usize::MAX
    }
}

#[cfg(test)]
mod info_highlighter_tests {
    use super::*;
    use iced_text::Highlighter;

    #[test]
    fn highlights_only_the_status_name_and_colon() {
        let mut highlighter = InfoHighlighter;
        assert_eq!(
            highlighter
                .highlight_line("Config path: /tmp/config.toml")
                .collect::<Vec<_>>(),
            vec![(0..12, ())]
        );
        assert!(highlighter.highlight_line("plain text").next().is_none());
    }
}

#[cfg(test)]
mod log_shaping_tests {
    use super::{log_line_shaping, Shaping};

    #[test]
    fn ascii_uses_basic_shaping() {
        assert_eq!(
            log_line_shaping("22:31:04.120  INFO  login  hello"),
            Shaping::Basic
        );
        assert_eq!(log_line_shaping("12"), Shaping::Basic);
    }

    #[test]
    fn cjk_uses_advanced_shaping() {
        assert_eq!(log_line_shaping("team 张 春晖 id X"), Shaping::Advanced);
    }
}

#[cfg(test)]
mod log_copy_tests {
    use super::*;

    fn sample_lines() -> Vec<logging::DisplayLine> {
        vec![
            logging::DisplayLine {
                seq: 4,
                time: "22:31:04.120".into(),
                level: log::Level::Info,
                module: "login".into(),
                message: "one".into(),
            },
            logging::DisplayLine {
                seq: 12,
                time: "22:31:04.121".into(),
                level: log::Level::Error,
                module: "login".into(),
                message: "two".into(),
            },
        ]
    }

    #[test]
    fn copy_uses_the_highlighted_line() {
        let lines = sample_lines();
        let mut selection = logging::LineSelection::default();
        selection.click(12);
        assert!(selection.copy_text(&lines).contains("two"));
        assert!(!selection.copy_text(&lines).contains("one"));
    }

    #[test]
    fn copy_without_highlight_joins_all_bodies() {
        let text = logging::LineSelection::default().copy_text(&sample_lines());
        assert!(text.contains("one"));
        assert!(text.contains("two"));
        assert!(text.contains('\n'));
    }

    #[test]
    fn copy_line_body_is_that_row_only() {
        let lines = sample_lines();
        let text = logging::line_body(&lines, 12).unwrap();
        assert!(text.contains("two"));
        assert!(!text.contains("one"));
    }
}

fn spinner(angle: f32, color: u32, size: f32) -> Element<'static, Message> {
    canvas(Spinner { angle, color })
        .width(size)
        .height(size)
        .into()
}

struct Spinner {
    angle: f32,
    color: u32,
}

impl canvas::Program<Message> for Spinner {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let stroke = 1.5;
        let radius = (bounds.width.min(bounds.height) - stroke) / 2.0;
        let path = canvas::Path::new(|builder| {
            builder.arc(canvas::path::Arc {
                center: Point::new(bounds.width / 2.0, bounds.height / 2.0),
                radius,
                start_angle: Radians(self.angle),
                end_angle: Radians(self.angle + std::f32::consts::TAU * 0.75),
            });
        });
        frame.stroke(
            &path,
            canvas::Stroke::default()
                .with_color(rgb(self.color))
                .with_width(stroke)
                .with_line_cap(canvas::LineCap::Round),
        );
        vec![frame.into_geometry()]
    }
}

fn knob<'a>(on: bool, disabled: bool) -> Element<'a, Message> {
    container(Space::new().width(KNOB).height(KNOB))
        .width(KNOB)
        .height(KNOB)
        .style(move |_| container::Style {
            background: Some(rgb(if on && !disabled { CHROME } else { OFF_GRAY }).into()),
            border: Border {
                radius: (KNOB / 2.0).into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

fn card_style(border: u32) -> container::Style {
    container::Style {
        background: Some(rgb(CARD).into()),
        border: Border {
            color: rgb(border),
            width: CARD_BORDER_WIDTH,
            radius: CONTROL_RADIUS.into(),
        },
        ..Default::default()
    }
}

fn search_status_style() -> container::Style {
    container::Style {
        background: Some(rgb(SEARCH_EMPTY_BG).into()),
        border: Border {
            color: rgb(LINE),
            width: CARD_BORDER_WIDTH,
            radius: CONTROL_RADIUS.into(),
        },
        ..Default::default()
    }
}

fn truncate_device_option_text(value: &str) -> String {
    let text_width = WINDOW_WIDTH
        - CONTENT_PAD_X * 2.0
        - 2.0
        - DEVICE_DROPDOWN_PADDING * 2.0
        - DEVICE_OPTION_PAD_X * 2.0
        - DEVICE_LIST_ICON_SIZE
        - DEVICE_OPTION_ICON_GAP * 2.0
        - DEVICE_OPTION_MARK_WIDTH;
    let estimated_char_width = |character: char| {
        if !character.is_ascii() {
            SMALL_SIZE
        } else if character.is_ascii_whitespace() {
            SMALL_SIZE * 0.3
        } else if character.is_ascii_punctuation() {
            SMALL_SIZE * 0.4
        } else if character.is_ascii_uppercase() {
            SMALL_SIZE * 0.65
        } else if character.is_ascii_digit() {
            SMALL_SIZE * 0.55
        } else {
            SMALL_SIZE * 0.5
        }
    };
    if value.chars().map(estimated_char_width).sum::<f32>() <= text_width {
        return value.to_string();
    }

    let ellipsis_width = SMALL_SIZE;
    let mut width = 0.0;
    let mut truncated = String::new();
    for character in value.chars() {
        let character_width = estimated_char_width(character);
        if width + character_width + ellipsis_width > text_width {
            truncated.push('…');
            return truncated;
        }
        truncated.push(character);
        width += character_width;
    }
    truncated
}

#[cfg(test)]
mod device_option_text_tests {
    use super::truncate_device_option_text;

    #[test]
    fn truncates_long_device_options_with_an_ellipsis() {
        let value = "iPad：iPad (A16) · network ".repeat(4);
        assert!(truncate_device_option_text(&value).ends_with('…'));
    }

    #[test]
    fn leaves_short_device_options_unchanged() {
        let value = "iPad · network";
        assert_eq!(truncate_device_option_text(value), value);
    }
}

/// Rounded, dashed drop zone; iced containers only draw solid borders.
struct DashedBox {
    highlighted: bool,
}

impl canvas::Program<Message> for DashedBox {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let inset = DROP_BORDER_WIDTH / 2.0;
        let path = canvas::Path::rounded_rectangle(
            Point::new(inset, inset),
            Size::new(
                bounds.width - DROP_BORDER_WIDTH,
                bounds.height - DROP_BORDER_WIDTH,
            ),
            (DROP_RADIUS - inset).into(),
        );
        frame.fill(
            &path,
            rgb(if self.highlighted {
                DROP_HOVER_BG
            } else {
                PILL_BG
            }),
        );
        frame.stroke(
            &path,
            canvas::Stroke {
                width: DROP_BORDER_WIDTH,
                line_dash: canvas::LineDash {
                    segments: &[DROP_BORDER_WIDTH * 2.0, DROP_BORDER_WIDTH],
                    offset: 0,
                },
                ..canvas::Stroke::default().with_color(rgb(if self.highlighted {
                    LINK
                } else {
                    DROP_BORDER
                }))
            },
        );
        vec![frame.into_geometry()]
    }
}
