//! iced shell: window + read-only doctor status.

use iced::widget::{button, column, row, text};
use iced::{window, Color, Element, Fill, Task};
use muxdrome_core::DoctorSnapshot;

use crate::status::{
    apple_id_label, config_file_label, devices_label, load_snapshot, log_snapshot,
    needs_login_banner, session_label, usbmuxd_label, CONFIG_MISSING_HINT, LOAD_ERROR,
    NEED_LOGIN_HINT, PAGE_HINT,
};

pub fn run() -> anyhow::Result<()> {
    iced::application(StatusApp::boot, StatusApp::update, StatusApp::view)
        .title("muxdrome")
        .window(window::Settings {
            size: iced::Size::new(640.0, 640.0),
            ..Default::default()
        })
        .run()
        .map_err(|err| anyhow::anyhow!("iced GUI failed: {err}"))
}

#[derive(Default)]
struct StatusApp {
    loading: bool,
    snapshot: Option<DoctorSnapshot>,
    error: Option<String>,
}

#[derive(Debug, Clone)]
enum Message {
    Refresh,
    Loaded(Result<DoctorSnapshot, String>),
}

impl StatusApp {
    fn boot() -> (Self, Task<Message>) {
        let mut app = Self::default();
        let task = app.start_refresh();
        (app, task)
    }

    fn start_refresh(&mut self) -> Task<Message> {
        if self.loading {
            return Task::none();
        }
        self.loading = true;
        self.error = None;
        Task::perform(
            async { load_snapshot().await.map_err(|err| err.to_string()) },
            Message::Loaded,
        )
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Refresh => self.start_refresh(),
            Message::Loaded(result) => {
                self.loading = false;
                match result {
                    Ok(snapshot) => {
                        log_snapshot(&snapshot);
                        self.snapshot = Some(snapshot);
                        self.error = None;
                    }
                    Err(detail) => {
                        log::error!("gui status failed");
                        log::debug!("gui status: {detail}");
                        self.error = Some(LOAD_ERROR.into());
                    }
                }
                Task::none()
            }
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let mut body = column![text("muxdrome").size(22), text(PAGE_HINT)].spacing(10);

        if self.loading && self.snapshot.is_none() {
            body = body.push(text("Loading status…"));
        }

        if let Some(message) = &self.error {
            body = body.push(text(message).color(Color::from_rgb(0.75, 0.15, 0.15)));
        }

        if let Some(snapshot) = self.snapshot.as_ref() {
            if !snapshot.config_present {
                body = body.push(
                    text(format!(
                        "Config file missing at {}. {CONFIG_MISSING_HINT}",
                        snapshot.config_path.display()
                    ))
                    .color(Color::from_rgb(0.70, 0.45, 0.05)),
                );
            } else if needs_login_banner(snapshot) {
                body = body.push(text(NEED_LOGIN_HINT).color(Color::from_rgb(0.70, 0.45, 0.05)));
            }

            if !snapshot.usbmuxd_reachable {
                body = body.push(
                    text(muxdrome_core::UNREACHABLE).color(Color::from_rgb(0.75, 0.15, 0.15)),
                );
            }

            body = body
                .push(status_row(
                    "Config path",
                    snapshot.config_path.display().to_string(),
                ))
                .push(status_row("Config file", config_file_label(snapshot)))
                .push(status_row("Apple ID", apple_id_label(snapshot)))
                .push(status_row(
                    "Keychain session",
                    session_label(snapshot.session),
                ))
                .push(status_row("usbmuxd", usbmuxd_label(snapshot)))
                .push(status_row("Devices", devices_label(snapshot)))
                .push(status_row("isideload", snapshot.isideload_version))
                .push(status_row("idevice", snapshot.idevice_version));
        }

        let refresh_label = if self.loading {
            "Refreshing…"
        } else {
            "Refresh"
        };
        let refresh =
            button(refresh_label).on_press_maybe((!self.loading).then_some(Message::Refresh));

        body.push(refresh)
            .spacing(10)
            .padding(16)
            .width(Fill)
            .into()
    }
}

fn status_row<'a>(label: &'a str, value: impl Into<String>) -> Element<'a, Message> {
    row![
        text(label)
            .width(148)
            .color(Color::from_rgb(0.40, 0.40, 0.40)),
        text(value.into()),
    ]
    .spacing(12)
    .into()
}
