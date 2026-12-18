//! gpui-kit shell: window + read-only doctor status.

use std::sync::OnceLock;

use gpui_kit::component::{
    alert::Alert,
    button::{Button, ButtonVariants as _},
    label::Label,
    ActiveTheme, Disableable as _,
};
use gpui_kit::{
    div, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement, QuitMode, Render,
    SharedString, Styled, TaskExt, TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use muxdrome_core::DoctorSnapshot;
use tokio::runtime::Runtime;

use crate::status::{
    apple_id_label, config_file_label, devices_label, load_snapshot, log_snapshot,
    needs_login_banner, session_label, usbmuxd_label, CONFIG_MISSING_HINT, LOAD_ERROR,
    NEED_LOGIN_HINT, PAGE_HINT,
};

pub fn run() -> anyhow::Result<()> {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            let bounds = Bounds::centered(None, size(px(640.0), px(640.0)), cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("muxdrome".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                move |_, cx: &mut App| cx.new(StatusPage::new),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
    Ok(())
}

struct StatusPage {
    loading: bool,
    snapshot: Option<DoctorSnapshot>,
    error: Option<SharedString>,
}

impl StatusPage {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            loading: false,
            snapshot: None,
            error: None,
        };
        page.refresh(cx);
        page
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { load_snapshot_blocking() })
                .await;
            this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(snapshot) => {
                        log_snapshot(&snapshot);
                        this.snapshot = Some(snapshot);
                        this.error = None;
                    }
                    Err(err) => {
                        log::error!("gui status failed");
                        log::debug!("gui status: {err:#}");
                        this.error = Some(LOAD_ERROR.into());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn load_snapshot_blocking() -> anyhow::Result<DoctorSnapshot> {
    tokio_runtime().block_on(load_snapshot())
}

fn tokio_runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime")
    })
}

fn status_row(
    label: &'static str,
    value: impl Into<SharedString>,
    cx: &Context<StatusPage>,
) -> impl IntoElement {
    let muted = cx.theme().muted_foreground;
    div()
        .flex()
        .flex_row()
        .items_start()
        .gap_3()
        .py_1()
        .child(
            div()
                .w(px(148.))
                .flex_shrink_0()
                .text_color(muted)
                .child(label),
        )
        .child(div().flex_1().child(value.into()))
}

impl Render for StatusPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let loading = self.loading;
        let error = self.error.clone();
        let snapshot = self.snapshot.clone();

        let mut body = div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(Label::new("muxdrome"))
            .child(Label::new(PAGE_HINT));

        if loading && snapshot.is_none() {
            body = body.child(Label::new("Loading status…"));
        }

        if let Some(message) = error {
            body = body.child(Alert::error("status-error", message).banner());
        }

        if let Some(snapshot) = snapshot.as_ref() {
            if !snapshot.config_present {
                body = body.child(
                    Alert::warning(
                        "config-missing",
                        format!(
                            "Config file missing at {}. {CONFIG_MISSING_HINT}",
                            snapshot.config_path.display()
                        ),
                    )
                    .banner(),
                );
            } else if needs_login_banner(snapshot) {
                body = body.child(Alert::warning("need-login", NEED_LOGIN_HINT).banner());
            }

            if !snapshot.usbmuxd_reachable {
                body = body.child(Alert::error("usbmuxd", muxdrome_core::UNREACHABLE).banner());
            }

            body = body
                .child(status_row(
                    "Config path",
                    snapshot.config_path.display().to_string(),
                    cx,
                ))
                .child(status_row("Config file", config_file_label(snapshot), cx))
                .child(status_row("Apple ID", apple_id_label(snapshot), cx))
                .child(status_row(
                    "Keychain session",
                    session_label(snapshot.session),
                    cx,
                ))
                .child(status_row("usbmuxd", usbmuxd_label(snapshot), cx))
                .child(status_row("Devices", devices_label(snapshot), cx))
                .child(status_row("isideload", snapshot.isideload_version, cx))
                .child(status_row("idevice", snapshot.idevice_version, cx));
        }

        body.child(
            Button::new("refresh")
                .primary()
                .label(if loading { "Refreshing…" } else { "Refresh" })
                .disabled(loading)
                .loading(loading)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.refresh(cx);
                })),
        )
    }
}
