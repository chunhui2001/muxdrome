//! Minimal iced spike: open a window, press a button, run an async delay.
//!
//! Auto-verify (no manual click):
//!   SPIKE_AUTO_QUIT=1 cargo run
//! Exits 0 after the async task finishes (~1s).

use std::time::{Duration, Instant};

use iced::widget::{button, column, text};
use iced::{Element, Task, window};

fn main() -> iced::Result {
    iced::application(SpikeApp::boot, SpikeApp::update, SpikeApp::view)
        .title("muxdrome spike — iced")
        .window(window::Settings {
            size: iced::Size::new(420.0, 180.0),
            ..Default::default()
        })
        .run()
}

#[derive(Default)]
struct SpikeApp {
    status: String,
    busy: bool,
    auto_quit: bool,
}

#[derive(Debug, Clone)]
enum Message {
    Run,
    Done { elapsed_ms: u128 },
    Quit,
}

impl SpikeApp {
    fn boot() -> (Self, Task<Message>) {
        let auto_quit = std::env::var("SPIKE_AUTO_QUIT").ok().as_deref() == Some("1");
        let app = Self {
            status: "idle — press Run async task".into(),
            busy: false,
            auto_quit,
        };
        let task = if auto_quit {
            start_async_task()
        } else {
            Task::none()
        };
        (app, task)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Run => {
                if self.busy {
                    return Task::none();
                }
                self.busy = true;
                self.status = "running async sleep (1s)…".into();
                start_async_task()
            }
            Message::Done { elapsed_ms } => {
                self.busy = false;
                self.status = format!("done in {elapsed_ms} ms (iced Task)");
                eprintln!("SPIKE_OK iced async_done_ms={elapsed_ms}");
                if self.auto_quit {
                    Task::perform(
                        async {
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        },
                        |_| Message::Quit,
                    )
                } else {
                    Task::none()
                }
            }
            Message::Quit => iced::exit(),
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let run_label = if self.busy {
            "Running…"
        } else {
            "Run async task"
        };
        let run = if self.busy {
            button(run_label)
        } else {
            button(run_label).on_press(Message::Run)
        };

        column![
            text("muxdrome spike — iced").size(22),
            text("Button triggers iced::Task::perform (tokio sleep 1s)."),
            text(&self.status),
            run,
        ]
        .spacing(10)
        .padding(16)
        .into()
    }
}

fn start_async_task() -> Task<Message> {
    Task::perform(
        async {
            let started = Instant::now();
            tokio::time::sleep(Duration::from_secs(1)).await;
            started.elapsed().as_millis()
        },
        |elapsed_ms| Message::Done { elapsed_ms },
    )
}
