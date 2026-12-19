//! iced provider: compact window, Apple ID connect / quit.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use iced::font::Weight;
use iced::widget::text::Shaping;
use iced::widget::{
    button, canvas, column, container, mouse_area, row, scrollable, stack, svg, text, text_editor,
    text_input, Space,
};
use iced::{
    mouse, window, Alignment, Border, Color, Element, Fill, Font, Padding, Point, Radians,
    Rectangle, Renderer, Settings, Size, Subscription, Task, Theme,
};
use muxdrome_core::TwoFactorCallbackResponse;

use crate::common::account::{connect_on_worker, disconnect_on_worker};
use crate::common::app::{GuiApp, Screen, WINDOW_WIDTH};
use crate::common::copy;
use crate::common::icons;
use crate::common::interact::Prompt;
use crate::common::status::{
    devices_on_worker, doctor_report, doctor_rows_text, snapshot_on_worker,
};
use crate::common::style::*;

mod fonts;

struct FontSet {
    text: Font,
    button: Font,
    toggle: Font,
}

static FONTS: OnceLock<FontSet> = OnceLock::new();

fn font_set() -> &'static FontSet {
    FONTS.get().expect("fonts are loaded before the window opens")
}

pub fn run() -> anyhow::Result<()> {
    let loaded = fonts::Fonts::load();
    let set = FONTS.get_or_init(|| FontSet {
        text: loaded.text,
        button: loaded.button,
        toggle: loaded.toggle,
    });
    ::iced::application(CompactApp::boot, CompactApp::update, CompactApp::view)
        .title(copy::TITLE)
        .settings(Settings {
            default_font: set.text,
            fonts: loaded.data,
            default_text_size: FONT_SIZE.into(),
            antialiasing: true,
            ..Settings::default()
        })
        .subscription(CompactApp::subscription)
        .window(window::Settings {
            size: Size::new(WINDOW_WIDTH, crate::common::HOME_HEIGHT),
            decorations: false,
            transparent: true,
            resizable: false,
            min_size: Some(Size::new(WINDOW_WIDTH, crate::common::HOME_HEIGHT)),
            ..Default::default()
        })
        .style(|_, _| iced::theme::Style {
            background_color: Color::TRANSPARENT,
            text_color: rgb(TEXT),
        })
        .run()
        .map_err(|err| anyhow::anyhow!("iced GUI failed: {err}"))
}

struct CompactApp {
    app: GuiApp,
    window_id: Option<window::Id>,
    last_height: f32,
    email: String,
    password: String,
    password_visible: bool,
    anisette: String,
    code: String,
    spin: f32,
    doctor_content: text_editor::Content,
    doctor_copied: bool,
    doctor_copy_feedback_until: Option<Instant>,
}

impl Default for CompactApp {
    fn default() -> Self {
        Self {
            app: GuiApp::new(),
            window_id: None,
            last_height: crate::common::HOME_HEIGHT,
            email: String::new(),
            password: String::new(),
            password_visible: false,
            anisette: String::new(),
            code: String::new(),
            spin: 0.0,
            doctor_content: text_editor::Content::new(),
            doctor_copied: false,
            doctor_copy_feedback_until: None,
        }
    }
}

#[derive(Clone)]
enum Message {
    WindowId(Option<window::Id>),
    Loaded(Result<muxdrome_core::DoctorSnapshot, String>),
    DevicesLoaded(Result<Vec<muxdrome_core::ListedDevice>, String>),
    Tick,
    OpenWizard,
    ClickOn,
    CopyDoctor(String),
    DoctorTextAction(text_editor::Action),
    ToggleDoctorMenu,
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
    FillAnisette(String),
    SubmitAnisette,
    CodeChanged(String),
    TwoFactor(TwoFactorAction),
    NeedAnotherWay,
    Close,
    Drag,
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
            Self::Tick => f.write_str("Tick"),
            Self::OpenWizard => f.write_str("OpenWizard"),
            Self::ClickOn => f.write_str("ClickOn"),
            Self::CopyDoctor(_) => f.write_str("CopyDoctor"),
            Self::DoctorTextAction(_) => f.write_str("DoctorTextAction"),
            Self::ToggleDoctorMenu => f.write_str("ToggleDoctorMenu"),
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
            Self::FillAnisette(_) => f.write_str("FillAnisette"),
            Self::SubmitAnisette => f.write_str("SubmitAnisette"),
            Self::CodeChanged(_) => f.write_str("CodeChanged"),
            Self::TwoFactor(_) => f.write_str("TwoFactor"),
            Self::NeedAnotherWay => f.write_str("NeedAnotherWay"),
            Self::Close => f.write_str("Close"),
            Self::Drag => f.write_str("Drag"),
        }
    }
}

impl CompactApp {
    fn boot() -> (Self, Task<Message>) {
        let mut app = Self::default();
        let refresh = app.start_refresh();
        (
            app,
            Task::batch([refresh, window::latest().map(Message::WindowId)]),
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        ::iced::time::every(Duration::from_millis(50)).map(|_| Message::Tick)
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
                let poll = self.app.poll_worker();
                if poll.prompt_changed {
                    self.sync_drafts();
                }
                if self.app.anisette_checking() || self.app.anisette_probes_pending() {
                    self.spin = (self.spin + 0.28) % std::f32::consts::TAU;
                }
                if self.app.device_dropdown_open {
                    self.spin = (self.spin + 0.12) % std::f32::consts::TAU;
                }
                if self.app.begin_device_refresh() {
                    return Task::perform(devices_on_worker(), Message::DevicesLoaded);
                }
                Task::none()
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
            Message::CopyDoctor(report) => {
                self.doctor_copied = true;
                self.doctor_copy_feedback_until =
                    Some(Instant::now() + Duration::from_millis(300));
                iced::clipboard::write(report)
            }
            Message::DoctorTextAction(action) => {
                if !action.is_edit() {
                    self.doctor_content.perform(action);
                }
                Task::none()
            }
            Message::ToggleDoctorMenu => {
                self.doctor_copied = false;
                self.doctor_copy_feedback_until = None;
                self.app.toggle_doctor_menu();
                if self.app.screen == Screen::Doctor {
                    self.sync_doctor_content();
                }
                Task::none()
            }
            Message::ToggleDeviceDropdown => {
                if self.app.toggle_device_dropdown() {
                    self.start_device_refresh()
                } else {
                    Task::none()
                }
            }
            Message::SelectDevice(udid) => {
                self.app.select_device(&udid);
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
                self.hide_password();
                self.code.clear();
                self.start_refresh()
            }
            Message::AnisetteChanged(value) => {
                if !self.app.anisette_checking() {
                    self.anisette = value;
                    self.app.anisette_draft = self.anisette.clone();
                }
                Task::none()
            }
            Message::FillAnisette(url) => {
                self.anisette = url.clone();
                self.app.fill_anisette(url.clone());
                if self.app.anisette_draft != url {
                    self.anisette = self.app.anisette_draft.clone();
                }
                Task::none()
            }
            Message::SubmitAnisette => {
                self.app.anisette_draft = self.anisette.clone();
                self.app.submit_anisette();
                Task::none()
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
            Message::Close => match self.window_id {
                Some(id) => window::close(id),
                None => window::latest().and_then(window::close),
            },
            Message::Drag => match self.window_id {
                Some(id) => window::drag(id),
                None => Task::none(),
            },
        };
        Task::batch([task, self.resize_if_needed()])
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

    fn view(&self) -> Element<'_, Message> {
        let body = match self.app.screen {
            Screen::Home => self.home(),
            Screen::Doctor => self.doctor(),
            Screen::ConfirmDisconnect => self.confirm(),
            Screen::Login => self.login(),
            Screen::Anisette => self.anisette(),
            Screen::TwoFactor => self.two_factor(),
        };
        container(column![self.titlebar(), body])
            .width(Fill)
            .height(Fill)
            .style(|_| container::Style {
                background: Some(rgb(BODY).into()),
                text_color: Some(rgb(TEXT)),
                ..Default::default()
            })
            .into()
    }

    fn titlebar(&self) -> Element<'_, Message> {
        let bar = container(
            row![
                mouse_area(bar_button(copy::MENU)).on_press(Message::ToggleDoctorMenu),
                label(copy::TITLE, BAR_TITLE_SIZE)
                    .font(weight(Weight::Semibold))
                    .width(Fill)
                    .align_x(Alignment::Center),
                mouse_area(bar_button(copy::CLOSE)).on_press(Message::Close),
            ]
            .align_y(Alignment::Center)
            .padding([0.0, BAR_PAD_X]),
        )
        .width(Fill)
        .height(BAR_HEIGHT)
        .align_y(Alignment::Center)
        .style(|_| container::Style {
            background: Some(rgb(CHROME).into()),
            text_color: Some(rgb(WHITE)),
            ..Default::default()
        });
        mouse_area(bar).on_press(Message::Drag).into()
    }

    fn home(&self) -> Element<'_, Message> {
        let on = self.app.account_on();
        let toggle_row = if on {
            row![
                spaced_label(copy::ON, TEXT),
                Space::new().width(Fill),
                knob(true)
            ]
        } else {
            row![
                knob(false),
                Space::new().width(Fill),
                spaced_label(copy::OFF, OFF_GRAY)
            ]
        };
        let (left, right) = if on {
            (TOGGLE_PAD_FAR, TOGGLE_PAD_NEAR)
        } else {
            (TOGGLE_PAD_NEAR, TOGGLE_PAD_FAR)
        };
        let toggle = mouse_area(
            container(toggle_row.align_y(Alignment::Center))
                .padding(Padding {
                    top: 0.0,
                    right: right + TOGGLE_BORDER,
                    bottom: 0.0,
                    left: left + TOGGLE_BORDER,
                })
                .width(Fill)
                .height(TOGGLE_HEIGHT)
                .align_y(Alignment::Center)
                .style(|_| container::Style {
                    background: Some(rgb(PILL_BG).into()),
                    border: Border {
                        color: rgb(PILL_BORDER),
                        width: TOGGLE_BORDER,
                        radius: (TOGGLE_HEIGHT / 2.0).into(),
                    },
                    ..Default::default()
                }),
        )
        .on_press(if on {
            Message::ClickOn
        } else {
            Message::OpenWizard
        });

        let device = container(
            row![
                device_icon(self.app.device_row_icon(), FONT_SIZE),
                label(self.app.device_row_label(), FONT_SIZE)
                    .width(Fill)
                    .wrapping(text::Wrapping::None),
                chevron(),
            ]
            .spacing(SELECT_GAP)
            .align_y(Alignment::Center),
        )
        .padding([0.0, SELECT_PAD_X + 1.0])
        .width(Fill)
        .height(CONTROL_HEIGHT)
        .align_y(Alignment::Center)
        .style(|_| card_style(LINE));
        let device: Element<'_, Message> = mouse_area(device)
            .on_press(Message::ToggleDeviceDropdown)
            .into();
        let device_search: Element<'_, Message> = if self.app.device_dropdown_open {
            if !self.app.devices.is_empty() {
                let mut options = column![].spacing(2.0);
                for device in self.app.devices.iter().take(10) {
                    let udid = device.udid.clone();
                    let selected = self.app.selected_device.as_deref() == Some(&device.udid);
                    let description =
                        format!("{}：{} · {}", device.name, device.model, device.connection);
                    let mark = if selected { "✓" } else { "" };
                    let option = container(
                        row![
                            device_icon(device.kind_icon, SMALL_SIZE),
                            column![
                                label(description, SMALL_SIZE)
                                    .width(Fill)
                                    .wrapping(text::Wrapping::None),
                                label(device.udid.clone(), SMALL_SIZE)
                                    .color(rgb(MUTED))
                                    .width(Fill)
                                    .wrapping(text::Wrapping::None),
                            ]
                            .spacing(2.0)
                            .width(Fill),
                            label(mark, FONT_SIZE),
                        ]
                        .spacing(SELECT_GAP)
                        .align_y(Alignment::Center),
                    )
                    .padding([6.0, SELECT_PAD_X])
                    .width(Fill)
                    .height(46.0)
                    .style(|_| card_style(LINE));
                    options = options.push(
                        mouse_area(option).on_press(Message::SelectDevice(udid)),
                    );
                }
                let height = (self.app.devices.len().min(10) as f32 * 46.0).max(46.0);
                container(scrollable(options).height(height))
                    .padding(4.0)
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
                let searching = self.app.devices_loading || !self.app.device_list_loaded;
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
                container(
                    row![
                        indicator,
                        column![
                            label(title, FONT_SIZE),
                            label(message, SMALL_SIZE).color(rgb(MUTED)),
                        ]
                        .spacing(2.0),
                    ]
                    .spacing(SELECT_GAP)
                    .align_y(Alignment::Center),
                )
                .padding([SELECT_PAD_X, SELECT_PAD_X + 1.0])
                .width(Fill)
                .height(68.0)
                .style(|_| card_style(LINE))
                .into()
            }
        } else {
            Space::new().height(0).into()
        };

        let lines: Vec<&str> = if on {
            copy::DROP_IPA.lines().collect()
        } else {
            vec![copy::ACCOUNT_DISCONNECTED, copy::CLICK_TO_CONNECT]
        };
        let drop_text = lines.into_iter().fold(column![], |col, line| {
            col.push(label(line, FONT_SIZE).color(rgb(MUTED)))
        });
        let drop: Element<'_, Message> = stack![
            canvas(DashedBox).width(Fill).height(Fill),
            container(drop_text.align_x(Alignment::Center))
                .padding(DROP_PAD + DROP_BORDER_WIDTH)
                .center(Fill),
        ]
        .width(Fill)
        .height(Fill)
        .into();
        let drop: Element<'_, Message> = if on || self.app.device_dropdown_open {
            drop
        } else {
            mouse_area(drop).on_press(Message::OpenWizard).into()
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

        let home_content = column![toggle, device, drop]
            .spacing(GAP)
            .padding([CONTENT_PAD_Y, CONTENT_PAD_X])
            .height(Fill);
        let home_content: Element<'_, Message> = if self.app.device_dropdown_open {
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
            stack![home_content, overlay]
                .width(Fill)
                .height(Fill)
                .into()
        } else {
            home_content.into()
        };
        column![
            home_content,
            footer_bar(Some(entry.into()))
        ]
        .height(Fill)
        .into()
    }

    fn doctor(&self) -> Element<'_, Message> {
        let mut rows = column![].spacing(GAP).padding([CONTENT_PAD_Y, CONTENT_PAD_X]);
        if let Some(snapshot) = &self.app.snapshot {
            rows = rows.push(
                row![
                    label("Doctor", TITLE_SIZE).font(weight(Weight::Bold)),
                    Space::new().width(Fill),
                    mouse_area(
                        container(icon_with_color(
                            icons::COPY,
                            SMALL_SIZE,
                            if self.doctor_copied { SUCCESS } else { MUTED },
                        ))
                        .width(24.0)
                        .height(24.0)
                        .center_x(24.0)
                        .center_y(24.0),
                    )
                        .on_press(Message::CopyDoctor(doctor_report(snapshot)))
                        .interaction(mouse::Interaction::Pointer),
                ]
                .align_y(Alignment::Center),
            );
            rows = rows.push(
                text_editor(&self.doctor_content)
                    .height(Fill)
                    .size(SMALL_SIZE)
                    .padding(0.0)
                    .on_action(Message::DoctorTextAction),
            );
        } else {
            rows = rows.push(label("Doctor", TITLE_SIZE).font(weight(Weight::Bold)));
            rows = rows.push(hint(if self.app.loading {
                "Loading…"
            } else {
                copy::LOAD_ERROR
            }));
        }
        rows.height(Fill).into()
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
                btn(copy::DISCONNECT, Tone::Primary, (!busy).then_some(Message::Disconnect))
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
        let status: Element<'_, Message> = if connecting {
            hint(copy::CONNECTING).into()
        } else if let Some(error) = &self.app.error {
            error_text(error).into()
        } else {
            hint(copy::PASSWORD_SAVED).into()
        };
        form_shell(
            copy::CONNECT_TITLE,
            column![
                labeled(
                    copy::APPLE_ID,
                    field_input("name@example.com", &self.email)
                        .on_input(Message::EmailChanged)
                        .into(),
                ),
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
        let mut presets = column![].spacing(PRESET_GAP);
        for url in suggestions {
            let selected =
                copy::anisette_host(&url) == copy::anisette_host(&self.app.anisette_draft);
            let mut text = label(copy::anisette_host(&url), SMALL_SIZE)
                .line_height(PRESET_LINE_HEIGHT);
            if selected {
                text = text.font(weight(Weight::Semibold));
            }
            let mark: Element<'_, Message> = match self.app.anisette_check(&url) {
                Some(true) => emoji(copy::ANISETTE_OK, SMALL_SIZE).into(),
                Some(false) => emoji(copy::ANISETTE_FAIL, SMALL_SIZE).into(),
                None => spinner(self.spin, MUTED, SMALL_SIZE),
            };
            let content = row![text.width(Fill), mark]
                .spacing(SELECT_GAP)
                .align_y(Alignment::Center);
            let mut preset = preset_button(content.into(), [PRESET_PAD_Y, PRESET_PAD_X], selected);
            if !self.app.anisette_checking() {
                preset = preset.on_press(Message::FillAnisette(url));
            }
            presets = presets.push(preset);
        }
        let status: Element<'_, Message> = match &self.app.error {
            Some(error) => error_text(error).into(),
            None => hint(copy::ANISETTE_HINT).into(),
        };
        form_shell(
            copy::ANISETTE_TITLE,
            column![
                status,
                labeled(
                    copy::URL,
                    if self.app.anisette_checking() {
                        field_input("https://…", &self.anisette).into()
                    } else {
                        field_input("https://…", &self.anisette)
                            .on_input(Message::AnisetteChanged)
                            .into()
                    },
                ),
                labeled(copy::SUGGESTED, presets.into()),
            ]
            .spacing(GAP)
            .into(),
            anisette_continue(self.app.anisette_checking(), self.spin),
        )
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
            btn_sized(title, tone, Some(Message::TwoFactor(action)), ROW_BUTTON_SIZE).width(Fill)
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

fn bar_button<'a>(glyph: &'static str) -> Element<'a, Message> {
    container(label(glyph, BAR_ICON_SIZE).shaping(Shaping::Advanced))
        .width(BAR_BUTTON_WIDTH)
        .align_x(Alignment::Center)
        .into()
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
                container(icon(if visible { icons::EYE_OFF } else { icons::EYE }, EYE_ICON_SIZE))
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

fn btn<'a>(title: &'static str, tone: Tone, on_press: Option<Message>) -> button::Button<'a, Message> {
    btn_sized(title, tone, on_press, FONT_SIZE)
}

fn btn_sized<'a>(
    title: &'static str,
    tone: Tone,
    on_press: Option<Message>,
    size: f32,
) -> button::Button<'a, Message> {
    button(
        label(title, size)
            .font(font_set().button)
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
                color: border.map(rgb).unwrap_or(Color::TRANSPARENT).scale_alpha(alpha),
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

fn anisette_continue(checking: bool, spin: f32) -> Element<'static, Message> {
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
        btn(copy::CONTINUE, Tone::Primary, Some(Message::SubmitAnisette))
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

fn chevron() -> Element<'static, Message> {
    icon(icons::CHEVRON_DOWN, CHEVRON_SIZE)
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

fn knob<'a>(on: bool) -> Element<'a, Message> {
    container(Space::new().width(KNOB).height(KNOB))
        .width(KNOB)
        .height(KNOB)
        .style(move |_| container::Style {
            background: Some(rgb(if on { CHROME } else { OFF_GRAY }).into()),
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
            width: 1.0,
            radius: CONTROL_RADIUS.into(),
        },
        ..Default::default()
    }
}

/// Rounded, dashed drop zone; iced containers only draw solid borders.
struct DashedBox;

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
            Size::new(bounds.width - DROP_BORDER_WIDTH, bounds.height - DROP_BORDER_WIDTH),
            (DROP_RADIUS - inset).into(),
        );
        frame.fill(&path, rgb(PILL_BG));
        frame.stroke(
            &path,
            canvas::Stroke {
                width: DROP_BORDER_WIDTH,
                line_dash: canvas::LineDash {
                    segments: &[DROP_BORDER_WIDTH * 2.0, DROP_BORDER_WIDTH],
                    offset: 0,
                },
                ..canvas::Stroke::default().with_color(rgb(DROP_BORDER))
            },
        );
        vec![frame.into_geometry()]
    }
}
