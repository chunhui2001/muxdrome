//! iced provider: doctor status plus Apple ID connect / quit.

use std::collections::HashMap;
use std::time::Duration;

use iced::widget::{button, column, row, text, text_editor, text_input};
use iced::{window, Border, Color, Element, Fill, Subscription, Task, Theme};
use muxdrome_core::TwoFactorCallbackResponse;

use crate::common::account::{connect_on_worker, disconnect_on_worker, CONNECTING, PAGE_HINT};
use crate::common::app::GuiApp;
use crate::common::copy;
use crate::common::interact::Prompt;
use crate::common::status::snapshot_on_worker;

pub fn run() -> anyhow::Result<()> {
    ::iced::application(StatusApp::boot, StatusApp::update, StatusApp::view)
        .title(copy::TITLE)
        .subscription(StatusApp::subscription)
        .window(window::Settings {
            size: ::iced::Size::new(680.0, 760.0),
            ..Default::default()
        })
        .run()
        .map_err(|err| anyhow::anyhow!("iced GUI failed: {err}"))
}

struct StatusApp {
    app: GuiApp,
    draft: String,
    password: String,
    copy_fields: HashMap<String, text_editor::Content>,
}

impl Default for StatusApp {
    fn default() -> Self {
        Self {
            app: GuiApp::new(),
            draft: String::new(),
            password: String::new(),
            copy_fields: HashMap::new(),
        }
    }
}

#[derive(Clone)]
enum Message {
    Refresh,
    Loaded(Result<muxdrome_core::DoctorSnapshot, String>),
    Connect,
    Disconnect,
    ConnectFinished(Result<(), String>),
    DisconnectFinished(Result<String, String>),
    Tick,
    DraftChanged(String),
    PasswordChanged(String),
    Pick(String),
    Submit,
    CancelPrompt,
    TwoFactor(TwoFactorAction),
    CopyText {
        id: String,
        action: text_editor::Action,
    },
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
            Self::Refresh => f.write_str("Refresh"),
            Self::Loaded(_) => f.write_str("Loaded"),
            Self::Connect => f.write_str("Connect"),
            Self::Disconnect => f.write_str("Disconnect"),
            Self::ConnectFinished(_) => f.write_str("ConnectFinished"),
            Self::DisconnectFinished(_) => f.write_str("DisconnectFinished"),
            Self::Tick => f.write_str("Tick"),
            Self::DraftChanged(_) => f.write_str("DraftChanged"),
            Self::Pick(_) => f.write_str("Pick"),
            Self::Submit => f.write_str("Submit"),
            Self::CancelPrompt => f.write_str("CancelPrompt"),
            Self::TwoFactor(_) => f.write_str("TwoFactor"),
            Self::CopyText { id, .. } => write!(f, "CopyText({id})"),
        }
    }
}

impl StatusApp {
    fn boot() -> (Self, Task<Message>) {
        let mut app = Self::default();
        let task = app.start_refresh();
        app.prepare_copy_fields();
        (app, task)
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

    fn start_connect(&mut self) -> Task<Message> {
        let Some(bridge) = self.app.begin_connect() else {
            return Task::none();
        };
        self.draft.clear();
        self.password.clear();
        Task::perform(connect_on_worker(bridge), Message::ConnectFinished)
    }

    fn start_disconnect(&mut self) -> Task<Message> {
        if !self.app.begin_disconnect() {
            return Task::none();
        }
        Task::perform(disconnect_on_worker(), Message::DisconnectFinished)
    }

    fn sync_prompt(&mut self) {
        let poll = self.app.poll_worker();
        if poll.prompt_changed {
            self.draft.clear();
            self.password.clear();
            if let Some(value) = self.app.prompt_prefill() {
                self.draft = value;
            }
        }
    }

    fn ensure_copy_field(&mut self, id: &str, value: &str) {
        let stale = self
            .copy_fields
            .get(id)
            .map(|content| content.text() != value)
            .unwrap_or(true);
        if stale {
            self.copy_fields
                .insert(id.to_string(), text_editor::Content::with_text(value));
        }
    }

    fn prepare_copy_fields(&mut self) {
        self.ensure_copy_field("title", copy::TITLE);
        self.ensure_copy_field("page-hint", PAGE_HINT);
        if self.app.loading && self.app.snapshot.is_none() {
            self.ensure_copy_field("loading-status", copy::LOADING_STATUS);
        }
        if let Some(message) = self.app.error.clone() {
            self.ensure_copy_field("status-error", &message);
        }
        if let Some(message) = self.app.notice.clone() {
            self.ensure_copy_field("status-ok", &message);
        }
        if let Some(message) = self.app.config_missing_banner() {
            self.ensure_copy_field("config-missing", &message);
        } else if let Some(message) = self.app.need_login_banner() {
            self.ensure_copy_field("need-login", message);
        }
        if let Some(message) = self.app.usbmuxd_banner() {
            self.ensure_copy_field("usbmuxd", message);
        }
        if let Some(rows) = self.app.status_rows() {
            for (index, (label, value)) in rows.into_iter().enumerate() {
                self.ensure_copy_field(&format!("status-label-{index}"), label);
                self.ensure_copy_field(&format!("status-value-{index}"), &value);
            }
        }
        if self.app.prompt.is_none() && self.app.busy {
            self.ensure_copy_field("connecting", CONNECTING);
        }
        if let Some(prompt) = self.app.prompt.clone() {
            self.prepare_prompt_copy_fields(&prompt);
        }
    }

    fn prepare_prompt_copy_fields(&mut self, prompt: &Prompt) {
        match prompt {
            Prompt::ConnectAccount { .. } | Prompt::ExistingAccount { .. } => {
                self.ensure_copy_field("choose-apple-id", copy::CHOOSE_APPLE_ID);
                self.ensure_copy_field("new-email", copy::NEW_EMAIL);
            }
            Prompt::Anisette { .. } => {
                self.ensure_copy_field("anisette-title", copy::ANISETTE_TITLE);
                self.ensure_copy_field("anisette-hint", copy::ANISETTE_HINT);
            }
            Prompt::Password { email, retry } => {
                self.ensure_copy_field("password-title", &copy::password_title(email));
                self.ensure_copy_field("password-hint", copy::PASSWORD_HINT);
                if *retry {
                    self.ensure_copy_field("password-retry", copy::PASSWORD_RETRY);
                }
            }
            Prompt::TwoFactor { params } => {
                self.ensure_copy_field("2fa-title", copy::TWO_FACTOR_TITLE);
                self.ensure_copy_field("2fa-wait", &params.wait);
                if let Some(error) = &params.error {
                    self.ensure_copy_field("2fa-error", error);
                }
            }
            Prompt::Text { prompt } => {
                self.ensure_copy_field("generic-prompt", prompt);
            }
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = match message {
            Message::Refresh => self.start_refresh(),
            Message::Loaded(result) => {
                self.app.finish_refresh(result);
                Task::none()
            }
            Message::Connect => self.start_connect(),
            Message::Disconnect => self.start_disconnect(),
            Message::ConnectFinished(result) => {
                self.app.finish_connect(result);
                self.password.clear();
                self.draft.clear();
                self.start_refresh()
            }
            Message::DisconnectFinished(result) => {
                self.app.finish_disconnect(result);
                self.start_refresh()
            }
            Message::Tick => {
                if self.app.busy {
                    self.sync_prompt();
                }
                Task::none()
            }
            Message::DraftChanged(value) => {
                self.draft = value;
                Task::none()
            }
            Message::PasswordChanged(value) => {
                self.password = value;
                Task::none()
            }
            Message::Pick(value) => {
                self.app.pick(value);
                self.draft.clear();
                Task::none()
            }
            Message::Submit => {
                if self.app.is_password_prompt() {
                    let password = std::mem::take(&mut self.password);
                    self.app.submit_text(password);
                } else {
                    let value = std::mem::take(&mut self.draft);
                    self.app.submit_text(value);
                }
                Task::none()
            }
            Message::CancelPrompt => {
                self.app.cancel_prompt();
                self.password.clear();
                self.draft.clear();
                Task::none()
            }
            Message::TwoFactor(action) => {
                let response = match action {
                    TwoFactorAction::Submit => {
                        TwoFactorCallbackResponse::SubmitCode(self.draft.trim().to_string())
                    }
                    TwoFactorAction::Resend => TwoFactorCallbackResponse::ResendCode,
                    TwoFactorAction::Devices => TwoFactorCallbackResponse::SendToDevices,
                    TwoFactorAction::Sms(id) => TwoFactorCallbackResponse::SendSms(id),
                    TwoFactorAction::Abort => TwoFactorCallbackResponse::Abort,
                };
                self.app.submit_two_factor(response);
                self.draft.clear();
                Task::none()
            }
            Message::CopyText { id, action } => {
                if !action.is_edit() {
                    if let Some(content) = self.copy_fields.get_mut(&id) {
                        content.perform(action);
                    }
                }
                Task::none()
            }
        };
        self.prepare_copy_fields();
        task
    }

    fn view(&self) -> Element<'_, Message> {
        let fields = &self.copy_fields;
        let mut body = column![
            copyable_text(&fields, "title", None, Some(22.0)),
            copyable_text(&fields, "page-hint", None, None),
        ]
        .spacing(10);

        if self.app.loading && self.app.snapshot.is_none() {
            body = body.push(copyable_text(&fields, "loading-status", None, None));
        }

        if self.app.error.is_some() {
            body = body.push(copyable_text(
                &fields,
                "status-error",
                Some(Color::from_rgb(0.75, 0.15, 0.15)),
                None,
            ));
        }
        if self.app.notice.is_some() {
            body = body.push(copyable_text(
                &fields,
                "status-ok",
                Some(Color::from_rgb(0.15, 0.45, 0.20)),
                None,
            ));
        }

        if self.app.config_missing_banner().is_some() {
            body = body.push(copyable_text(
                &fields,
                "config-missing",
                Some(Color::from_rgb(0.70, 0.45, 0.05)),
                None,
            ));
        } else if self.app.need_login_banner().is_some() {
            body = body.push(copyable_text(
                &fields,
                "need-login",
                Some(Color::from_rgb(0.70, 0.45, 0.05)),
                None,
            ));
        }

        if self.app.usbmuxd_banner().is_some() {
            body = body.push(copyable_text(
                &fields,
                "usbmuxd",
                Some(Color::from_rgb(0.75, 0.15, 0.15)),
                None,
            ));
        }

        if let Some(rows) = self.app.status_rows() {
            for (index, _) in rows.into_iter().enumerate() {
                body = body.push(status_row(&fields, index));
            }
        }

        body = body.push(self.actions_row());

        if let Some(prompt) = &self.app.prompt {
            body = body.push(self.prompt_panel(&fields, prompt));
        } else if self.app.busy {
            body = body.push(copyable_text(&fields, "connecting", None, None));
        }

        body.spacing(10).padding(16).width(Fill).into()
    }

    fn actions_row(&self) -> Element<'_, Message> {
        let refresh_label = if self.app.loading {
            copy::REFRESHING
        } else {
            copy::REFRESH
        };
        let refresh = button(refresh_label)
            .on_press_maybe((!self.app.loading && !self.app.busy).then_some(Message::Refresh));
        let connect =
            button(copy::CONNECT).on_press_maybe((!self.app.busy).then_some(Message::Connect));
        let disconnect = button(copy::DISCONNECT)
            .on_press_maybe((!self.app.busy && self.app.can_quit()).then_some(Message::Disconnect));
        row![refresh, connect, disconnect].spacing(8).into()
    }

    fn prompt_panel<'a>(
        &'a self,
        fields: &'a HashMap<String, text_editor::Content>,
        prompt: &'a Prompt,
    ) -> Element<'a, Message> {
        match prompt {
            Prompt::ConnectAccount { current, accounts } => {
                let mut panel =
                    column![copyable_text(fields, "choose-apple-id", None, None)].spacing(6);
                if let Some(email) = current {
                    panel = panel.push(
                        button(text(copy::keep_current_account(email)))
                            .on_press(Message::Pick(email.clone())),
                    );
                }
                for email in accounts {
                    panel = panel.push(
                        button(text(copy::account_choice_label(email, current.as_deref())))
                            .on_press(Message::Pick(email.clone())),
                    );
                }
                panel = panel
                    .push(copyable_text(fields, "new-email", None, None))
                    .push(text_input("Apple ID email", &self.draft).on_input(Message::DraftChanged))
                    .push(prompt_buttons());
                panel.into()
            }
            Prompt::ExistingAccount { current, accounts } => {
                let mut panel =
                    column![copyable_text(fields, "choose-apple-id", None, None)].spacing(6);
                for email in accounts {
                    panel = panel.push(
                        button(text(copy::account_choice_label(email, current.as_deref())))
                            .on_press(Message::Pick(email.clone())),
                    );
                }
                panel
                    .push(button(copy::CANCEL).on_press(Message::CancelPrompt))
                    .into()
            }
            Prompt::Anisette {
                current,
                suggestions,
            } => {
                let mut panel = column![
                    copyable_text(fields, "anisette-title", None, None),
                    copyable_text(fields, "anisette-hint", None, None),
                ]
                .spacing(6);
                if let Some(url) = current {
                    panel = panel.push(
                        button(text(copy::keep_current_anisette(url)))
                            .on_press(Message::Pick(url.clone())),
                    );
                }
                for url in suggestions {
                    panel =
                        panel.push(button(text(url.clone())).on_press(Message::Pick(url.clone())));
                }
                panel = panel
                    .push(text_input("https://…", &self.draft).on_input(Message::DraftChanged))
                    .push(prompt_buttons());
                panel.into()
            }
            Prompt::Password { retry, .. } => {
                let mut panel = column![
                    copyable_text(fields, "password-title", None, None),
                    copyable_text(fields, "password-hint", None, None),
                ]
                .spacing(6);
                if *retry {
                    panel = panel.push(copyable_text(
                        fields,
                        "password-retry",
                        Some(Color::from_rgb(0.75, 0.15, 0.15)),
                        None,
                    ));
                }
                panel
                    .push(
                        text_input("Apple ID password", &self.password)
                            .secure(true)
                            .on_input(Message::PasswordChanged),
                    )
                    .push(prompt_buttons())
                    .into()
            }
            Prompt::TwoFactor { params } => {
                let mut panel = column![
                    copyable_text(fields, "2fa-title", None, None),
                    copyable_text(fields, "2fa-wait", None, None),
                ]
                .spacing(6);
                if params.error.is_some() {
                    panel = panel.push(copyable_text(
                        fields,
                        "2fa-error",
                        Some(Color::from_rgb(0.75, 0.15, 0.15)),
                        None,
                    ));
                }
                panel = panel
                    .push(text_input("6-digit code", &self.draft).on_input(Message::DraftChanged));
                let mut actions = row![
                    button(copy::SUBMIT_CODE).on_press(Message::TwoFactor(TwoFactorAction::Submit)),
                    button(copy::CANCEL).on_press(Message::TwoFactor(TwoFactorAction::Abort)),
                ]
                .spacing(8);
                if params.can_resend {
                    actions = actions.push(
                        button(copy::RESEND).on_press(Message::TwoFactor(TwoFactorAction::Resend)),
                    );
                }
                if params.can_send_devices {
                    actions = actions.push(
                        button(copy::SEND_TO_DEVICES)
                            .on_press(Message::TwoFactor(TwoFactorAction::Devices)),
                    );
                }
                panel = panel.push(actions);
                for (id, number) in &params.numbers {
                    panel = panel.push(
                        button(text(copy::sms_label(number)))
                            .on_press(Message::TwoFactor(TwoFactorAction::Sms(*id))),
                    );
                }
                panel.into()
            }
            Prompt::Text { .. } => column![
                copyable_text(fields, "generic-prompt", None, None),
                text_input("", &self.draft).on_input(Message::DraftChanged),
                prompt_buttons(),
            ]
            .spacing(6)
            .into(),
        }
    }
}

fn prompt_buttons<'a>() -> Element<'a, Message> {
    row![
        button(copy::CONTINUE).on_press(Message::Submit),
        button(copy::CANCEL).on_press(Message::CancelPrompt),
    ]
    .spacing(8)
    .into()
}

fn copyable_text<'a>(
    fields: &'a HashMap<String, text_editor::Content>,
    id: &str,
    color: Option<Color>,
    size: Option<f32>,
) -> Element<'a, Message> {
    let content = fields
        .get(id)
        .expect("copyable text is prepared before view");
    let message_id = id.to_string();
    let mut editor = text_editor(content)
        .id(id.to_string())
        .padding(0)
        .on_action(move |action| Message::CopyText {
            id: message_id.clone(),
            action,
        })
        .style(move |theme: &Theme, _status| {
            let palette = theme.extended_palette();
            text_editor::Style {
                background: Color::TRANSPARENT.into(),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: 0.0.into(),
                },
                placeholder: Color::TRANSPARENT,
                value: color.unwrap_or(palette.background.base.text),
                selection: palette.primary.weak.color,
            }
        });
    if let Some(size) = size {
        editor = editor.size(size);
    }
    editor.into()
}

fn status_row<'a>(
    fields: &'a HashMap<String, text_editor::Content>,
    index: usize,
) -> Element<'a, Message> {
    let muted = Color::from_rgb(0.40, 0.40, 0.40);
    row![
        iced::widget::container(copyable_text(
            fields,
            &format!("status-label-{index}"),
            Some(muted),
            None,
        ))
        .width(148),
        copyable_text(fields, &format!("status-value-{index}"), None, None),
    ]
    .spacing(12)
    .into()
}
