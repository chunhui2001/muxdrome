//! Minimal gpui spike: open a window, press a button, run an async delay.
//!
//! Auto-verify (no manual click):
//!   SPIKE_AUTO_QUIT=1 cargo run
//! Exits 0 after the async task finishes (~1s).
//!
//! macOS note: gpui_platform_apple compiles Metal shaders at build time and
//! needs full Xcode plus the Metal Toolchain (`xcrun metal`), not just
//! Command Line Tools. gpui 0.3.0 also needs rustc 1.100+.
//! See docs/11-gpui-build-env.md.

use std::time::{Duration, Instant};

use gpui::{
    App, AppContext, Bounds, Context, InteractiveElement, IntoElement, ParentElement, QuitMode,
    Render, SharedString, StatefulInteractiveElement, Styled, TaskExt, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, rgb, size,
};
use gpui_platform::application;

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
                this.status = format!("done in {elapsed_ms} ms (gpui timer)").into();
                eprintln!("SPIKE_OK gpui async_done_ms={elapsed_ms}");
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
        let button_label: SharedString = if busy {
            "Running…".into()
        } else {
            "Run async task".into()
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(rgb(0xf5f5f5))
            .text_color(rgb(0x1a1a1a))
            .child(
                div()
                    .text_xl()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("muxdrome spike — gpui"),
            )
            .child(div().child("Button triggers gpui BackgroundExecutor::timer (1s)."))
            .child(div().child(status))
            .child(
                div()
                    .id("run")
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(if busy { rgb(0xbbbbbb) } else { rgb(0x2563eb) })
                    .text_color(rgb(0xffffff))
                    .cursor_pointer()
                    .when(!busy, |el| {
                        el.on_click(cx.listener(|this, _, _, cx| {
                            this.start_task(cx);
                        }))
                    })
                    .child(button_label),
            )
    }
}

fn main() {
    let auto_quit = std::env::var("SPIKE_AUTO_QUIT").ok().as_deref() == Some("1");

    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(420.0), px(180.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                move |_, cx| {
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
