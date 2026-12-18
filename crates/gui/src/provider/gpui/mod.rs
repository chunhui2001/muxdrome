//! gpui-kit provider: doctor status plus Apple ID connect / quit.

use std::time::Duration;

use gpui_kit::component::{
    alert::Alert,
    button::{Button, ButtonVariants as _},
    input::{Input, InputState},
    text::TextView,
    ActiveTheme, Disableable as _,
};
use gpui_kit::{
    div, px, size, App, AppContext, Bounds, Context, ElementId, Entity, IntoElement, ParentElement,
    QuitMode, Render, SharedString, Styled, TaskExt, TitlebarOptions, Window, WindowBounds,
    WindowOptions,
};
use muxdrome_core::TwoFactorCallbackResponse;

use crate::common::account::{CONNECTING, PAGE_HINT};
use crate::common::app::GuiApp;
use crate::common::copy;
use crate::common::interact::Prompt;
use crate::common::status::snapshot_on_worker;

pub fn run() -> anyhow::Result<()> {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            let bounds = Bounds::centered(None, size(px(680.0), px(760.0)), cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some(copy::TITLE.into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                move |window, cx: &mut App| cx.new(|cx| StatusPage::new(window, cx)),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
    Ok(())
}

struct StatusPage {
    app: GuiApp,
    prefilled_key: String,
    text_input: Entity<InputState>,
    password_input: Entity<InputState>,
}

impl StatusPage {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            app: GuiApp::new(),
            prefilled_key: String::new(),
            text_input: cx.new(|cx| InputState::new(window, cx)),
            password_input: cx.new(|cx| InputState::new(window, cx).masked(true)),
        };
        page.refresh(cx);
        page.start_prompt_poll(cx);
        page
    }

    fn start_prompt_poll(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let keep = this
                .update(cx, |this, cx| {
                    this.sync_prompt(cx);
                    true
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    fn sync_prompt(&mut self, cx: &mut Context<Self>) {
        let poll = self.app.poll_worker();
        if poll.prompt_changed {
            self.prefilled_key.clear();
        }
        if poll.any() {
            cx.notify();
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.app.begin_refresh() {
            return;
        }
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { snapshot_on_worker().await })
                .await;
            this.update(cx, |this, cx| {
                this.app.finish_refresh(result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn start_connect(&mut self, cx: &mut Context<Self>) {
        let Some(bridge) = self.app.begin_connect() else {
            return;
        };
        self.prefilled_key.clear();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::common::account::connect_on_worker(bridge).await })
                .await;
            this.update(cx, |this, cx| {
                this.app.finish_connect(result);
                this.prefilled_key.clear();
                this.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    fn start_disconnect(&mut self, cx: &mut Context<Self>) {
        if !self.app.begin_disconnect() {
            return;
        }
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::common::account::disconnect_on_worker().await })
                .await;
            this.update(cx, |this, cx| {
                this.app.finish_disconnect(result);
                this.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    fn submit_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = if self.app.is_password_prompt() {
            self.password_input.read(cx).value().to_string()
        } else {
            self.text_input.read(cx).value().to_string()
        };
        self.clear_inputs(window, cx);
        self.app.submit_text(value);
        self.prefilled_key.clear();
        cx.notify();
    }

    fn pick(&mut self, value: String, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_inputs(window, cx);
        self.app.pick(value);
        self.prefilled_key.clear();
        cx.notify();
    }

    fn cancel_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_inputs(window, cx);
        self.app.cancel_prompt();
        self.prefilled_key.clear();
        cx.notify();
    }

    fn submit_two_factor(
        &mut self,
        response: TwoFactorCallbackResponse,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_inputs(window, cx);
        self.app.submit_two_factor(response);
        self.prefilled_key.clear();
        cx.notify();
    }

    fn clear_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.password_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.text_input
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    fn prefill_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(value) = self.app.prompt_prefill() {
            self.text_input
                .update(cx, |input, cx| input.set_value(value, window, cx));
        } else {
            self.clear_inputs(window, cx);
        }
    }
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Escape interface text for TextView HTML and keep consecutive spaces / newlines.
fn html_plain(text: &str) -> String {
    let escaped = html_escape(text);
    let mut out = String::with_capacity(escaped.len());
    let mut prev_space = false;
    for c in escaped.chars() {
        match c {
            '\n' => {
                out.push_str("<br>");
                prev_space = false;
            }
            ' ' if prev_space => out.push_str("&nbsp;"),
            ' ' => {
                out.push(' ');
                prev_space = true;
            }
            other => {
                out.push(other);
                prev_space = false;
            }
        }
    }
    out
}

fn copyable_text(id: impl Into<ElementId>, text: impl Into<SharedString>) -> TextView {
    let text: SharedString = text.into();
    TextView::html(id, html_plain(text.as_ref()))
        .selectable(true)
        .scrollable(false)
}

fn status_row(
    index: usize,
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
                .child(copyable_text(("status-label", index), label)),
        )
        .child(
            div()
                .flex_1()
                .child(copyable_text(("status-value", index), value)),
        )
}

impl Render for StatusPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.app.prompt.is_some() && self.prefilled_key != self.app.prompt_key() {
            self.prefill_prompt(window, cx);
            self.prefilled_key = self.app.prompt_key().to_string();
        }

        let loading = self.app.loading;
        let busy = self.app.busy;
        let error = self.app.error.clone();
        let notice = self.app.notice.clone();
        let prompt = self.app.prompt.clone();
        let rows = self.app.status_rows();
        let config_missing = self.app.config_missing_banner();
        let need_login = self.app.need_login_banner();
        let usbmuxd = self.app.usbmuxd_banner();
        let can_quit = self.app.can_quit();

        let mut body = div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(copyable_text("title", copy::TITLE))
            .child(copyable_text("page-hint", PAGE_HINT));

        if loading && rows.is_none() {
            body = body.child(copyable_text("loading-status", copy::LOADING_STATUS));
        }

        if let Some(message) = error {
            body = body.child(
                Alert::error("status-error", copyable_text("status-error-text", message)).banner(),
            );
        }
        if let Some(message) = notice {
            body = body.child(
                Alert::success("status-ok", copyable_text("status-ok-text", message)).banner(),
            );
        }

        if let Some(message) = config_missing {
            body = body.child(
                Alert::warning(
                    "config-missing",
                    copyable_text("config-missing-text", message),
                )
                .banner(),
            );
        } else if let Some(message) = need_login {
            body = body.child(
                Alert::warning("need-login", copyable_text("need-login-text", message)).banner(),
            );
        }

        if let Some(message) = usbmuxd {
            body = body
                .child(Alert::error("usbmuxd", copyable_text("usbmuxd-text", message)).banner());
        }

        if let Some(rows) = rows {
            for (index, (label, value)) in rows.into_iter().enumerate() {
                body = body.child(status_row(index, label, value, cx));
            }
        }

        body = body.child(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(
                    Button::new("refresh")
                        .primary()
                        .label(if loading {
                            copy::REFRESHING
                        } else {
                            copy::REFRESH
                        })
                        .disabled(loading || busy)
                        .loading(loading)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh(cx);
                        })),
                )
                .child(
                    Button::new("connect")
                        .label(copy::CONNECT)
                        .disabled(busy)
                        .loading(busy && prompt.is_none())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_connect(cx);
                        })),
                )
                .child(
                    Button::new("disconnect")
                        .label(copy::DISCONNECT)
                        .disabled(busy || !can_quit)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_disconnect(cx);
                        })),
                ),
        );

        if let Some(prompt) = prompt {
            body = body.child(self.prompt_panel(&prompt, cx));
        } else if busy {
            body = body.child(copyable_text("connecting", CONNECTING));
        }

        body
    }
}

impl StatusPage {
    fn prompt_panel(&self, prompt: &Prompt, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div().flex().flex_col().gap_2().pt_2();
        match prompt {
            Prompt::ConnectAccount { current, accounts } => {
                panel = panel.child(copyable_text("choose-apple-id", copy::CHOOSE_APPLE_ID));
                if let Some(email) = current {
                    let value = email.clone();
                    panel = panel.child(
                        Button::new("keep-account")
                            .label(copy::keep_current_account(email))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pick(value.clone(), window, cx);
                            })),
                    );
                }
                for (index, email) in accounts.iter().enumerate() {
                    let value = email.clone();
                    panel = panel.child(
                        Button::new(("account", index))
                            .label(copy::account_choice_label(email, current.as_deref()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pick(value.clone(), window, cx);
                            })),
                    );
                }
                panel = panel
                    .child(copyable_text("new-email", copy::NEW_EMAIL))
                    .child(Input::new(&self.text_input).id("apple-id-email"));
            }
            Prompt::ExistingAccount { current, accounts } => {
                panel = panel.child(copyable_text("choose-existing-id", copy::CHOOSE_APPLE_ID));
                for (index, email) in accounts.iter().enumerate() {
                    let value = email.clone();
                    panel = panel.child(
                        Button::new(("existing", index))
                            .label(copy::account_choice_label(email, current.as_deref()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pick(value.clone(), window, cx);
                            })),
                    );
                }
            }
            Prompt::Anisette {
                current,
                suggestions,
            } => {
                panel = panel
                    .child(copyable_text("anisette-title", copy::ANISETTE_TITLE))
                    .child(copyable_text("anisette-hint", copy::ANISETTE_HINT));
                if let Some(url) = current {
                    let value = url.clone();
                    panel = panel.child(
                        Button::new("keep-anisette")
                            .label(copy::keep_current_anisette(url))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pick(value.clone(), window, cx);
                            })),
                    );
                }
                for (index, url) in suggestions.iter().enumerate() {
                    let value = url.clone();
                    panel = panel.child(
                        Button::new(("anisette", index))
                            .label(url.clone())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pick(value.clone(), window, cx);
                            })),
                    );
                }
                panel = panel.child(Input::new(&self.text_input).id("anisette-url"));
            }
            Prompt::Password { email, retry } => {
                panel = panel
                    .child(copyable_text("password-title", copy::password_title(email)))
                    .child(copyable_text("password-hint", copy::PASSWORD_HINT));
                if *retry {
                    panel = panel.child(
                        Alert::error(
                            "password-retry",
                            copyable_text("password-retry-text", copy::PASSWORD_RETRY),
                        )
                        .banner(),
                    );
                }
                panel = panel.child(
                    Input::new(&self.password_input)
                        .id("apple-id-password")
                        .mask_toggle(),
                );
            }
            Prompt::TwoFactor { params } => {
                panel = panel
                    .child(copyable_text("2fa-title", copy::TWO_FACTOR_TITLE))
                    .child(copyable_text("2fa-wait", params.wait.clone()));
                if let Some(error) = &params.error {
                    panel = panel.child(
                        Alert::error("2fa-error", copyable_text("2fa-error-text", error.clone()))
                            .banner(),
                    );
                }
                panel = panel.child(Input::new(&self.text_input).id("two-factor-code"));
                let mut actions = div().flex().flex_row().gap_2().child(
                    Button::new("2fa-submit")
                        .primary()
                        .label(copy::SUBMIT_CODE)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let code = this.text_input.read(cx).value().to_string();
                            this.submit_two_factor(
                                TwoFactorCallbackResponse::SubmitCode(code),
                                window,
                                cx,
                            );
                        })),
                );
                if params.can_resend {
                    actions =
                        actions.child(Button::new("2fa-resend").label(copy::RESEND).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.submit_two_factor(
                                    TwoFactorCallbackResponse::ResendCode,
                                    window,
                                    cx,
                                );
                            }),
                        ));
                }
                if params.can_send_devices {
                    actions = actions.child(
                        Button::new("2fa-devices")
                            .label(copy::SEND_TO_DEVICES)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_two_factor(
                                    TwoFactorCallbackResponse::SendToDevices,
                                    window,
                                    cx,
                                );
                            })),
                    );
                }
                actions = actions.child(Button::new("2fa-abort").label(copy::CANCEL).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.submit_two_factor(TwoFactorCallbackResponse::Abort, window, cx);
                    }),
                ));
                panel = panel.child(actions);
                for (id, number) in &params.numbers {
                    let sms_id = *id;
                    panel = panel.child(
                        Button::new(("sms", *id as usize))
                            .label(copy::sms_label(number))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.submit_two_factor(
                                    TwoFactorCallbackResponse::SendSms(sms_id),
                                    window,
                                    cx,
                                );
                            })),
                    );
                }
                return panel;
            }
            Prompt::Text { prompt } => {
                panel = panel
                    .child(copyable_text("generic-prompt-text", prompt.clone()))
                    .child(Input::new(&self.text_input).id("generic-prompt"));
            }
        }

        panel.child(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(
                    Button::new("prompt-continue")
                        .primary()
                        .label(copy::CONTINUE)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.submit_text(window, cx);
                        })),
                )
                .child(
                    Button::new("prompt-cancel")
                        .label(copy::CANCEL)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.cancel_prompt(window, cx);
                        })),
                ),
        )
    }
}
