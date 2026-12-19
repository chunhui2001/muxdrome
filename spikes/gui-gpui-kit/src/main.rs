//! Minimal gpui-kit spike: open a window, press a button, run an async delay.
//!
//! Auto-verify (no manual click):
//!   SPIKE_AUTO_QUIT=1 cargo run
//! Exits 0 after the async task finishes (~1s).
//!
//! gpui-kit sits on gpui 0.3. Same macOS build needs as spikes/gui-gpui:
//! full Xcode + Metal Toolchain, rustc 1.100+. See docs/11-gpui-build-env.md.

use std::time::{Duration, Instant};

use gpui_kit::component::{
    ActiveTheme, Disableable as _,
    button::{Button, ButtonVariants as _},
    label::Label,
};
use gpui_kit::{
    App, AppContext, Bounds, Context, IntoElement, ParentElement, QuitMode, Render, SharedString,
    Styled, TaskExt, Window, WindowBounds, WindowOptions, div, px, size,
};

struct SpikeApp {
    status: SharedString,
    busy: bool,
    auto_quit: bool,
}

impl SpikeApp {
    fn start_task(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = "running async sleep (1s)…".into();
        cx.notify();

        let started = Instant::now();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(1))
                .await;
            let elapsed_ms = started.elapsed().as_millis();
            this.update(cx, |this, cx| {
                this.busy = false;
                this.status = format!("done in {elapsed_ms} ms (gpui-kit timer)").into();
                eprintln!("SPIKE_OK gpui-kit async_done_ms={elapsed_ms}");
                cx.notify();
                if this.auto_quit {
                    cx.spawn(async move |_, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(200))
                            .await;
                        cx.update(|cx| cx.quit());
                    })
                    .detach();
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for SpikeApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy;
        let status = self.status.clone();
        let button_label = if busy {
            "Running…"
        } else {
            "Run async task"
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(Label::new("muxdrome spike — gpui-kit"))
            .child(Label::new(
                "Button triggers gpui BackgroundExecutor::timer (1s).",
            ))
            .child(Label::new(status))
            .child(
                Button::new("run")
                    .primary()
                    .label(button_label)
                    .disabled(busy)
                    .loading(busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.start_task(cx);
                    })),
            )
    }
}

fn main() {
    let auto_quit = std::env::var("SPIKE_AUTO_QUIT").ok().as_deref() == Some("1");

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            let bounds = Bounds::centered(None, size(px(420.0), px(220.0)), cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                move |_, cx: &mut App| {
                    let entity = cx.new(|_| SpikeApp {
                        status: "idle — press Run async task".into(),
                        busy: false,
                        auto_quit,
                    });
                    if auto_quit {
                        entity.update(cx, |this, cx| this.start_task(cx));
                    }
                    entity
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
