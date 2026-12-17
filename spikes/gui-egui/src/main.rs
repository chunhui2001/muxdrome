//! Minimal egui/eframe spike: open a window, press a button, run an async delay.
//!
//! Auto-verify (no manual click):
//!   SPIKE_AUTO_QUIT=1 cargo run
//! Exits 0 after the async task finishes (~1s).

use eframe::egui;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

enum Msg {
    Done { elapsed_ms: u128 },
}

struct SpikeApp {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    status: String,
    busy: bool,
    auto_quit: bool,
    started_auto: bool,
    done_at: Option<Instant>,
}

impl SpikeApp {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            status: "idle — press Run async task".into(),
            busy: false,
            auto_quit: std::env::var("SPIKE_AUTO_QUIT").ok().as_deref() == Some("1"),
            started_auto: false,
            done_at: None,
        }
    }

    fn start_task(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = "running async sleep (1s)…".into();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let started = Instant::now();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let _ = tx.send(Msg::Done {
                elapsed_ms: started.elapsed().as_millis(),
            });
            ctx.request_repaint();
        });
    }

    fn poll_messages(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Done { elapsed_ms } => {
                    self.busy = false;
                    self.status = format!("done in {elapsed_ms} ms (egui + tokio)");
                    self.done_at = Some(Instant::now());
                    eprintln!("SPIKE_OK egui async_done_ms={elapsed_ms}");
                }
            }
        }
    }
}

impl eframe::App for SpikeApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_messages();

        if self.auto_quit && !self.started_auto {
            self.started_auto = true;
            self.start_task(ctx);
        }

        if self.auto_quit {
            if let Some(done_at) = self.done_at {
                if done_at.elapsed() >= Duration::from_millis(200) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("muxdrome spike — egui");
            ui.label("Button triggers tokio::sleep(1s) off the UI thread.");
            ui.add_space(8.0);
            ui.label(&self.status);
            ui.add_space(8.0);
            let label = if self.busy {
                "Running…"
            } else {
                "Run async task"
            };
            if ui
                .add_enabled(!self.busy, egui::Button::new(label))
                .clicked()
            {
                self.start_task(&ctx);
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let _enter = rt.enter();
    std::thread::spawn(move || {
        rt.block_on(async {
            loop {
                tokio::time::sleep(Duration::from_secs(3600)).await;
            }
        });
    });

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([420.0, 180.0])
            .with_title("muxdrome spike — egui"),
        ..Default::default()
    };
    eframe::run_native(
        "muxdrome spike — egui",
        options,
        Box::new(|cc| Ok(Box::new(SpikeApp::new(cc)))),
    )
}
