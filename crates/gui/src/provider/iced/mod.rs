//! iced provider: compact window, Apple ID connect / quit.

use std::sync::OnceLock;
use std::time::Duration;

use iced::font::Weight;
use iced::widget::text::Shaping;
use iced::widget::{
    button, canvas, column, container, mouse_area, row, scrollable, stack, text, text_input,
    Space,
};
use iced::{
    mouse, window, Alignment, Border, Color, Element, Fill, Font, Padding, Point, Rectangle,
    Renderer, Settings, Size, Subscription, Task, Theme,
};
use muxdrome_core::TwoFactorCallbackResponse;

use crate::common::account::{connect_on_worker, disconnect_on_worker};
use crate::common::app::{GuiApp, Screen, WINDOW_WIDTH};
use crate::common::copy;
use crate::common::interact::Prompt;
use crate::common::status::snapshot_on_worker;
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
    anisette: String,
    code: String,
    new_email: String,
}

impl Default for CompactApp {
    fn default() -> Self {
        Self {
            app: GuiApp::new(),
            window_id: None,
            last_height: crate::common::HOME_HEIGHT,
            email: String::new(),
            password: String::new(),
            anisette: String::new(),
            code: String::new(),
            new_email: String::new(),
        }
    }
}

#[derive(Clone)]
enum Message {
    WindowId(Option<window::Id>),
    Loaded(Result<muxdrome_core::DoctorSnapshot, String>),
    Tick,
    OpenWizard,
    ClickOn,
    CancelDisconnect,
    Disconnect,
    DisconnectFinished(Result<String, String>),
    PickAccount(String),
    NewEmailChanged(String),
    ContinueNewEmail,
    Back,
    EmailChanged(String),
    PasswordChanged(String),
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
            Self::Tick => f.write_str("Tick"),
            Self::OpenWizard => f.write_str("OpenWizard"),
            Self::ClickOn => f.write_str("ClickOn"),
            Self::CancelDisconnect => f.write_str("CancelDisconnect"),
            Self::Disconnect => f.write_str("Disconnect"),
            Self::DisconnectFinished(_) => f.write_str("DisconnectFinished"),
            Self::PickAccount(_) => f.write_str("PickAccount"),
            Self::NewEmailChanged(_) => f.write_str("NewEmailChanged"),
            Self::ContinueNewEmail => f.write_str("ContinueNewEmail"),
            Self::Back => f.write_str("Back"),
            Self::EmailChanged(_) => f.write_str("EmailChanged"),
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

    fn start_login(&mut self) -> Task<Message> {
        let Some(bridge) = self
            .app
            .begin_login(self.email.clone(), std::mem::take(&mut self.password))
        else {
            return Task::none();
        };
        Task::perform(connect_on_worker(bridge), Message::ConnectFinished)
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
                Task::none()
            }
            Message::Tick => {
                if self.app.busy {
                    let poll = self.app.poll_worker();
                    if poll.prompt_changed {
                        self.sync_drafts();
                    }
                }
                Task::none()
            }
            Message::OpenWizard => {
                self.app.open_connect_wizard();
                self.email = self.app.login_email.clone();
                self.password.clear();
                Task::none()
            }
            Message::ClickOn => {
                self.app.click_on();
                Task::none()
            }
            Message::CancelDisconnect => {
                self.app.cancel_disconnect();
                Task::none()
            }
            Message::Disconnect => self.start_disconnect(),
            Message::DisconnectFinished(result) => {
                self.app.finish_disconnect(result);
                self.start_refresh()
            }
            Message::PickAccount(email) => {
                self.app.pick_account(email.clone());
                self.email = email;
                self.password.clear();
                Task::none()
            }
            Message::NewEmailChanged(value) => {
                self.new_email = value;
                Task::none()
            }
            Message::ContinueNewEmail => {
                if self.app.continue_new_email(self.new_email.clone()) {
                    self.email = self.app.login_email.clone();
                    self.password.clear();
                }
                Task::none()
            }
            Message::Back => {
                if self.app.busy {
                    self.app.cancel_connect();
                } else {
                    self.app.back_from_wizard();
                }
                self.password.clear();
                Task::none()
            }
            Message::EmailChanged(value) => {
                self.email = value;
                Task::none()
            }
            Message::PasswordChanged(value) => {
                self.password = value;
                Task::none()
            }
            Message::Login => self.start_login(),
            Message::ConnectFinished(result) => {
                self.app.finish_connect(result);
                self.password.clear();
                self.code.clear();
                self.start_refresh()
            }
            Message::AnisetteChanged(value) => {
                self.anisette = value;
                self.app.anisette_draft = self.anisette.clone();
                Task::none()
            }
            Message::FillAnisette(url) => {
                self.anisette = url.clone();
                self.app.fill_anisette(url);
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
            Screen::ConfirmDisconnect => self.confirm(),
            Screen::ChooseAccount => self.choose_account(),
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
                bar_button(copy::MENU),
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
                emoji(copy::DEVICE_ICON, FONT_SIZE),
                label(self.app.device_row_label(), FONT_SIZE)
                    .width(Fill)
                    .wrapping(text::Wrapping::None),
                label(copy::CHEVRON, FONT_SIZE).shaping(Shaping::Advanced),
            ]
            .spacing(SELECT_GAP)
            .align_y(Alignment::Center),
        )
        .padding([0.0, SELECT_PAD_X + 1.0])
        .width(Fill)
        .height(CONTROL_HEIGHT)
        .align_y(Alignment::Center)
        .style(|_| card_style(LINE));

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
        let drop: Element<'_, Message> = if on {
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
        .on_press(Message::OpenWizard);

        column![
            column![toggle, device, drop]
                .spacing(GAP)
                .padding([CONTENT_PAD_Y, CONTENT_PAD_X])
                .height(Fill),
            footer_bar(Some(entry.into()))
        ]
        .height(Fill)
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

    fn choose_account(&self) -> Element<'_, Message> {
        let mut list = column![].spacing(GAP);
        if let Some(error) = &self.app.error {
            list = list.push(error_text(error));
        }
        for email in &self.app.accounts {
            list = list.push(
                card_button(
                    label(
                        copy::account_choice_label(email, self.app.current_account.as_deref()),
                        FONT_SIZE,
                    ),
                    [ACCOUNT_PAD_Y, ACCOUNT_PAD_X],
                    false,
                )
                .on_press(Message::PickAccount(email.clone())),
            );
        }
        list = list
            .push(hint(copy::NEW_EMAIL))
            .push(field_input(copy::APPLE_ID, &self.new_email).on_input(Message::NewEmailChanged));
        form_shell(
            copy::CHOOSE_APPLE_ID,
            list.into(),
            back_primary(copy::CONTINUE, Message::ContinueNewEmail, !self.app.busy),
        )
    }

    fn login(&self) -> Element<'_, Message> {
        let busy = self.app.busy;
        let status: Element<'_, Message> = if busy {
            hint(copy::CONNECTING).into()
        } else if let Some(error) = &self.app.error {
            error_text(error).into()
        } else {
            hint(copy::PASSWORD_SAVED).into()
        };
        form_shell(
            copy::CONNECT_TITLE,
            column![
                hint(copy::APPLE_ID),
                field_input("name@example.com", &self.email).on_input(Message::EmailChanged),
                hint(copy::PASSWORD),
                field_input("", &self.password)
                    .secure(true)
                    .on_input(Message::PasswordChanged),
                status,
            ]
            .spacing(GAP)
            .into(),
            row![
                btn(copy::BACK, Tone::Secondary, (!busy).then_some(Message::Back))
                    .width(BACK_BUTTON_WIDTH),
                btn(
                    if busy { copy::CONNECTING } else { copy::LOGIN },
                    Tone::Primary,
                    (!busy).then_some(Message::Login)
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
            presets = presets.push(
                card_button(text, [PRESET_PAD_Y, PRESET_PAD_X], selected)
                    .on_press(Message::FillAnisette(url)),
            );
        }
        let status: Element<'_, Message> = match &self.app.error {
            Some(error) => error_text(error).into(),
            None => hint(copy::ANISETTE_HINT).into(),
        };
        form_shell(
            copy::ANISETTE_TITLE,
            column![
                status,
                hint(copy::URL),
                field_input("https://…", &self.anisette).on_input(Message::AnisetteChanged),
                hint(copy::SUGGESTED),
                presets,
            ]
            .spacing(GAP)
            .into(),
            back_primary(copy::CONTINUE, Message::SubmitAnisette, true),
        )
    }

    fn two_factor(&self) -> Element<'_, Message> {
        let params = match &self.app.prompt {
            Some(Prompt::TwoFactor { params }) => Some(params.clone()),
            _ => None,
        };
        let mut body = column![
            hint(self.app.two_factor_wait_text()),
            hint(copy::CODE),
            field_input(copy::CODE_PLACEHOLDER, &self.code).on_input(Message::CodeChanged),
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
            body = body.push(hint(copy::SEND_ANOTHER_WAY));
            if let Some(params) = params.as_ref() {
                if params.can_send_devices {
                    body = body.push(
                        card_button(
                            label(copy::SEND_TO_DEVICES, SMALL_SIZE),
                            [METHOD_PAD_Y, PRESET_PAD_X],
                            false,
                        )
                        .on_press(Message::TwoFactor(TwoFactorAction::Devices)),
                    );
                }
                for (id, number) in &params.numbers {
                    body = body.push(
                        card_button(
                            label(copy::sms_label(number), SMALL_SIZE),
                            [METHOD_PAD_Y, PRESET_PAD_X],
                            false,
                        )
                        .on_press(Message::TwoFactor(TwoFactorAction::Sms(*id))),
                    );
                }
            }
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

fn hint<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    label(content, SMALL_SIZE).color(rgb(MUTED))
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
    button(content.width(Fill))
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

fn back_primary<'a>(primary: &'static str, message: Message, enabled: bool) -> Element<'a, Message> {
    row![
        btn(copy::BACK, Tone::Secondary, enabled.then_some(Message::Back)).width(BACK_BUTTON_WIDTH),
        btn(primary, Tone::Primary, enabled.then_some(message)).width(Fill),
    ]
    .spacing(GAP)
    .into()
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
