//! gpui-kit provider: compact window, Apple ID connect / quit.

use std::time::Duration;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{
    div, px, relative, rgb, size, AnyElement, App, AppContext, Bounds, ClickEvent, Context, Div,
    ElementId, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    QuitMode, Render, SharedString, Stateful, StatefulInteractiveElement, Styled, TaskExt,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions,
};
use muxdrome_core::TwoFactorCallbackResponse;

use crate::common::app::{GuiApp, Screen, WINDOW_WIDTH};
use crate::common::copy;
use crate::common::interact::Prompt;
use crate::common::status::snapshot_on_worker;
use crate::common::style::*;

pub fn run() -> anyhow::Result<()> {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            let bounds = Bounds::centered(
                None,
                size(px(WINDOW_WIDTH), px(crate::common::HOME_HEIGHT)),
                cx,
            );
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some(copy::TITLE.into()),
                        appears_transparent: true,
                        traffic_light_position: None,
                    }),
                    app_owns_titlebar_drag: true,
                    is_resizable: false,
                    is_minimizable: false,
                    window_min_size: Some(size(px(WINDOW_WIDTH), px(crate::common::HOME_HEIGHT))),
                    window_background: WindowBackgroundAppearance::Transparent,
                    ..Default::default()
                },
                cx,
                move |window, cx: &mut App| {
                    #[cfg(target_os = "macos")]
                    window.set_native_titlebar_visibility(false);
                    crate::chrome::apply_corner_radius(window, WINDOW_RADIUS);
                    cx.new(|cx| CompactPage::new(window, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
    Ok(())
}

struct CompactPage {
    app: GuiApp,
    last_height: f32,
    email_input: Entity<InputState>,
    password_input: Entity<InputState>,
    anisette_input: Entity<InputState>,
    code_input: Entity<InputState>,
    new_email_input: Entity<InputState>,
}

impl CompactPage {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            app: GuiApp::new(),
            last_height: crate::common::HOME_HEIGHT,
            email_input: cx.new(|cx| {
                let mut input = InputState::new(window, cx);
                input.set_placeholder("name@example.com", window, cx);
                input
            }),
            password_input: cx.new(|cx| InputState::new(window, cx).masked(true)),
            anisette_input: cx.new(|cx| InputState::new(window, cx)),
            code_input: cx.new(|cx| {
                let mut input = InputState::new(window, cx);
                input.set_placeholder(copy::CODE_PLACEHOLDER, window, cx);
                input
            }),
            new_email_input: cx.new(|cx| {
                let mut input = InputState::new(window, cx);
                input.set_placeholder(copy::APPLE_ID, window, cx);
                input
            }),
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

    fn start_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let email = self.email_input.read(cx).value().to_string();
        let password = self.password_input.read(cx).value().to_string();
        let Some(bridge) = self.app.begin_login(email, password) else {
            cx.notify();
            return;
        };
        self.password_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::common::account::connect_on_worker(bridge).await })
                .await;
            this.update(cx, |this, cx| {
                this.app.finish_connect(result);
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

    fn sync_window_size(&mut self, window: &mut Window) {
        let height = self.app.window_height();
        if (height - self.last_height).abs() > f32::EPSILON {
            window.resize(size(px(WINDOW_WIDTH), px(height)));
            self.last_height = height;
        }
    }

    fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.app.screen {
            Screen::Login => {
                if self.email_input.read(cx).value().as_ref() != self.app.login_email
                    && !self.app.busy
                {
                    let email = self.app.login_email.clone();
                    self.email_input
                        .update(cx, |input, cx| input.set_value(email, window, cx));
                }
            }
            Screen::Anisette => {
                if self.anisette_input.read(cx).value().as_ref() != self.app.anisette_draft {
                    let url = self.app.anisette_draft.clone();
                    self.anisette_input
                        .update(cx, |input, cx| input.set_value(url, window, cx));
                }
            }
            _ => {}
        }
    }
}

impl Render for CompactPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_fields(window, cx);
        self.sync_window_size(window);

        let screen = self.app.screen;
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(BODY))
            .text_color(rgb(TEXT))
            .text_size(px(FONT_SIZE))
            .line_height(relative(LINE_HEIGHT))
            .child(self.titlebar(cx));

        root = match screen {
            Screen::Home => root.child(self.home(cx)),
            Screen::ConfirmDisconnect => root.child(self.confirm(cx)),
            Screen::ChooseAccount => root.child(self.choose_account(cx)),
            Screen::Login => root.child(self.login(cx)),
            Screen::Anisette => root.child(self.anisette(cx)),
            Screen::TwoFactor => root.child(self.two_factor(cx)),
        };
        root
    }
}

impl CompactPage {
    fn titlebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .h(px(BAR_HEIGHT))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .px(px(BAR_PAD_X))
            .bg(rgb(CHROME))
            .text_color(rgb(WHITE))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, window, _| {
                    window.start_window_move();
                }),
            )
            .child(
                div()
                    .id("menu")
                    .w(px(BAR_BUTTON_WIDTH))
                    .text_center()
                    .text_size(px(BAR_ICON_SIZE))
                    .child(copy::MENU)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .text_center()
                    .text_size(px(BAR_TITLE_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(copy::TITLE),
            )
            .child(
                div()
                    .id("close")
                    .w(px(BAR_BUTTON_WIDTH))
                    .text_center()
                    .text_size(px(BAR_ICON_SIZE))
                    .child(copy::CLOSE)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, window, cx| {
                            cx.stop_propagation();
                            window.remove_window();
                        }),
                    ),
            )
    }

    fn home(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.app.account_on();
        let device = self.app.device_row_label();
        let account = self.app.account_footer();
        let entry = div()
            .id("account-entry")
            .flex_1()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(FOOTER_GAP))
            .child(emoji(copy::ACCOUNT_ICON, SMALL_SIZE))
            .child(div().flex_1().child(account))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.app.open_connect_wizard();
                    cx.notify();
                }),
            );
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(
                content()
                    .child(self.toggle(on, cx))
                    .child(device_row(device))
                    .child(self.drop_area(on, cx)),
            )
            .child(footer_bar(Some(entry.into_any_element())))
    }

    fn toggle(&self, on: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let knob = div()
            .flex_none()
            .size(px(KNOB))
            .rounded_full()
            .bg(rgb(if on { CHROME } else { OFF_GRAY }));
        let label = spaced_label(
            if on { copy::ON } else { copy::OFF },
            if on { TEXT } else { OFF_GRAY },
        );
        let toggle = div()
            .id("account-toggle")
            .flex_none()
            .h(px(TOGGLE_HEIGHT))
            .rounded(px(TOGGLE_HEIGHT / 2.))
            .border(px(TOGGLE_BORDER))
            .border_color(rgb(PILL_BORDER))
            .bg(rgb(PILL_BG))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if on {
                        this.app.click_on();
                    } else {
                        this.app.open_connect_wizard();
                    }
                    cx.notify();
                }),
            );
        if on {
            toggle
                .pl(px(TOGGLE_PAD_FAR))
                .pr(px(TOGGLE_PAD_NEAR))
                .child(label)
                .child(knob)
        } else {
            toggle
                .pl(px(TOGGLE_PAD_NEAR))
                .pr(px(TOGGLE_PAD_FAR))
                .child(knob)
                .child(label)
        }
    }

    fn drop_area(&self, on: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let area = div()
            .id("drop-area")
            .flex_1()
            .min_h(px(0.))
            .rounded(px(DROP_RADIUS))
            .border(px(DROP_BORDER_WIDTH))
            .border_dashed()
            .border_color(rgb(DROP_BORDER))
            .bg(rgb(PILL_BG))
            .p(px(DROP_PAD))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_color(rgb(MUTED))
            .text_center();
        if on {
            copy::DROP_IPA
                .lines()
                .fold(area, |area, line| area.child(line))
        } else {
            area.child(copy::ACCOUNT_DISCONNECTED)
                .child(copy::CLICK_TO_CONNECT)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.app.open_connect_wizard();
                        cx.notify();
                    }),
                )
        }
    }

    fn confirm(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.app.busy;
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap(px(SHEET_GAP))
            .px(px(SHEET_PAD_X))
            .pt(px(SHEET_PAD_TOP))
            .pb(px(SHEET_PAD_BOTTOM))
            .child(page_title(copy::DISCONNECT_TITLE))
            .child(hint(copy::DISCONNECT_HINT))
            .child(
                div()
                    .mt_auto()
                    .flex()
                    .flex_col()
                    .gap(px(GAP))
                    .child(btn(
                        "disconnect",
                        copy::DISCONNECT,
                        Tone::Primary,
                        !busy,
                        cx.listener(|this, _, _, cx| this.start_disconnect(cx)),
                    ))
                    .child(btn(
                        "cancel-disconnect",
                        copy::CANCEL,
                        Tone::Secondary,
                        !busy,
                        cx.listener(|this, _, _, cx| {
                            this.app.cancel_disconnect();
                            cx.notify();
                        }),
                    )),
            )
    }

    fn choose_account(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = form_body();
        if let Some(error) = self.app.error.clone() {
            body = body.child(error_text(error));
        }
        for (index, email) in self.app.accounts.iter().enumerate() {
            let value = email.clone();
            body = body.child(
                card(("account", index))
                    .px(px(ACCOUNT_PAD_X))
                    .py(px(ACCOUNT_PAD_Y))
                    .child(copy::account_choice_label(
                        email,
                        self.app.current_account.as_deref(),
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.app.pick_account(value.clone());
                        cx.notify();
                    })),
            );
        }
        form_shell(
            "account-scroll",
            copy::CHOOSE_APPLE_ID,
            body.child(hint(copy::NEW_EMAIL))
                .child(field_input(&self.new_email_input, "new-apple-id")),
            back_primary_row(
                "account-back",
                copy::CONTINUE,
                !self.app.busy,
                cx,
                |this, _, window, cx| {
                    let email = this.new_email_input.read(cx).value().to_string();
                    if this.app.continue_new_email(email) {
                        this.email_input.update(cx, |input, cx| {
                            input.set_value(this.app.login_email.clone(), window, cx);
                        });
                    }
                    cx.notify();
                },
            ),
        )
    }

    fn login(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.app.busy;
        form_shell(
            "login-scroll",
            copy::CONNECT_TITLE,
            form_body()
                .child(hint(copy::APPLE_ID))
                .child(field_input(&self.email_input, "apple-id-email"))
                .child(hint(copy::PASSWORD))
                .child(field_input(&self.password_input, "apple-id-password"))
                .child(if busy {
                    hint(copy::CONNECTING).into_any_element()
                } else if let Some(error) = self.app.error.clone() {
                    error_text(error).into_any_element()
                } else {
                    hint(copy::PASSWORD_SAVED).into_any_element()
                }),
            bottom_row(
                btn(
                    "login-back",
                    copy::BACK,
                    Tone::Secondary,
                    !busy,
                    cx.listener(|this, _, _, cx| {
                        this.app.back_from_wizard();
                        cx.notify();
                    }),
                ),
                btn(
                    "login-submit",
                    if busy { copy::CONNECTING } else { copy::LOGIN },
                    Tone::Primary,
                    !busy,
                    cx.listener(|this, _, window, cx| this.start_login(window, cx)),
                ),
            ),
        )
    }

    fn anisette(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let suggestions = match &self.app.prompt {
            Some(Prompt::Anisette { suggestions, .. }) => suggestions.clone(),
            _ => muxdrome_core::suggested_anisette_urls()
                .iter()
                .map(|url| (*url).to_string())
                .collect(),
        };
        let mut presets = div().flex().flex_col().gap(px(PRESET_GAP));
        for (index, url) in suggestions.iter().enumerate() {
            let value = url.clone();
            let selected =
                copy::anisette_host(url) == copy::anisette_host(&self.app.anisette_draft);
            let mut preset = card(("anisette", index))
                .px(px(PRESET_PAD_X))
                .py(px(PRESET_PAD_Y))
                .text_size(px(SMALL_SIZE))
                .line_height(relative(PRESET_LINE_HEIGHT))
                .child(copy::anisette_host(url));
            if selected {
                preset = preset
                    .border_color(rgb(CHROME))
                    .font_weight(FontWeight(650.));
            }
            presets = presets.child(preset.on_click(cx.listener(move |this, _, window, cx| {
                this.app.fill_anisette(value.clone());
                this.anisette_input
                    .update(cx, |input, cx| input.set_value(value.clone(), window, cx));
                cx.notify();
            })));
        }
        let body = form_body()
            .child(if let Some(error) = self.app.error.clone() {
                error_text(error).into_any_element()
            } else {
                hint(copy::ANISETTE_HINT).into_any_element()
            })
            .child(hint(copy::URL))
            .child(field_input(&self.anisette_input, "anisette-url"))
            .child(hint(copy::SUGGESTED))
            .child(presets);
        form_shell(
            "anisette-scroll",
            copy::ANISETTE_TITLE,
            body,
            bottom_row(
                btn(
                    "anisette-back",
                    copy::BACK,
                    Tone::Secondary,
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.app.cancel_connect();
                        cx.notify();
                    }),
                ),
                btn(
                    "anisette-continue",
                    copy::CONTINUE,
                    Tone::Primary,
                    true,
                    cx.listener(|this, _, _, cx| {
                        let url = this.anisette_input.read(cx).value().to_string();
                        this.app.anisette_draft = url;
                        this.app.submit_anisette();
                        cx.notify();
                    }),
                ),
            ),
        )
    }

    fn submit_two_factor(&mut self, response: TwoFactorCallbackResponse, cx: &mut Context<Self>) {
        self.app.submit_two_factor(response);
        cx.notify();
    }

    fn two_factor(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let params = match &self.app.prompt {
            Some(Prompt::TwoFactor { params }) => Some(params.clone()),
            _ => None,
        };
        let mut body = form_body()
            .child(hint(self.app.two_factor_wait_text()))
            .child(hint(copy::CODE))
            .child(field_input(&self.code_input, "two-factor-code"));
        if let Some(error) = self.app.error.clone() {
            body = body.child(error_text(error));
        }
        if self.app.show_need_another_way() {
            body = body.child(
                div()
                    .id("need-another-way")
                    .cursor_pointer()
                    .text_size(px(LINK_SIZE))
                    .text_color(rgb(LINK))
                    .child(copy::NEED_ANOTHER_WAY)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.app.open_two_factor_methods();
                            cx.notify();
                        }),
                    ),
            );
        }
        if self.app.two_factor_methods {
            body = body.child(hint(copy::SEND_ANOTHER_WAY));
            if let Some(params) = params.as_ref() {
                if params.can_send_devices {
                    body = body.child(
                        method_card("2fa-devices", copy::SEND_TO_DEVICES).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.submit_two_factor(
                                    TwoFactorCallbackResponse::SendToDevices,
                                    cx,
                                );
                            },
                        )),
                    );
                }
                for (id, number) in &params.numbers {
                    let sms_id = *id;
                    body = body.child(
                        method_card(("sms", *id as usize), copy::sms_label(number)).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.submit_two_factor(
                                    TwoFactorCallbackResponse::SendSms(sms_id),
                                    cx,
                                );
                            }),
                        ),
                    );
                }
            }
        }
        form_shell(
            "two-factor-scroll",
            copy::TWO_FACTOR_TITLE,
            body,
            div()
                .flex()
                .flex_row()
                .gap(px(ROW_BUTTON_GAP))
                .text_size(px(ROW_BUTTON_SIZE))
                .child(
                    btn(
                        "2fa-submit",
                        copy::SUBMIT,
                        Tone::Primary,
                        true,
                        cx.listener(|this, _, window, cx| {
                            let code = this.code_input.read(cx).value().to_string();
                            this.code_input
                                .update(cx, |input, cx| input.set_value("", window, cx));
                            this.submit_two_factor(TwoFactorCallbackResponse::SubmitCode(code), cx);
                        }),
                    )
                    .flex_1(),
                )
                .child(
                    btn(
                        "2fa-resend",
                        copy::RESEND,
                        Tone::Secondary,
                        true,
                        cx.listener(|this, _, _, cx| {
                            this.submit_two_factor(TwoFactorCallbackResponse::ResendCode, cx);
                        }),
                    )
                    .flex_1(),
                )
                .child(
                    btn(
                        "2fa-cancel",
                        copy::CANCEL,
                        Tone::Secondary,
                        true,
                        cx.listener(|this, _, _, cx| {
                            this.submit_two_factor(TwoFactorCallbackResponse::Abort, cx);
                        }),
                    )
                    .flex_1(),
                ),
        )
    }
}

fn content() -> Div {
    div()
        .flex_1()
        .min_h(px(0.))
        .flex()
        .flex_col()
        .gap(px(GAP))
        .overflow_hidden()
        .px(px(CONTENT_PAD_X))
        .py(px(CONTENT_PAD_Y))
}

fn footer_bar(account: Option<AnyElement>) -> Div {
    div()
        .h(px(FOOTER_HEIGHT))
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .px(px(FOOTER_PAD_X))
        .gap(px(FOOTER_GAP))
        .border_t_1()
        .border_color(rgb(FOOTER_LINE))
        .bg(rgb(FOOTER_BG))
        .text_size(px(SMALL_SIZE))
        .text_color(rgb(MUTED))
        .child(account.unwrap_or_else(|| div().flex_1().into_any_element()))
        .child(copy::VERSION)
}

fn spaced_label(text: &'static str, color: u32) -> Div {
    text.chars().fold(
        div()
            .flex()
            .flex_row()
            .text_size(px(TOGGLE_LABEL_SIZE))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(color)),
        |row, ch| row.child(SharedString::from(ch.to_string())),
    )
    .gap(px(TOGGLE_LETTER_SPACING))
}

// gpui draws Apple Color Emoji larger and wider than WebKit at the same font size.
const EMOJI_SCALE: f32 = 0.79;
const EMOJI_ADVANCE: f32 = 1.05;

fn emoji(glyph: &'static str, font_size: f32) -> Div {
    div()
        .flex_none()
        .w(px(font_size * EMOJI_ADVANCE))
        .flex()
        .justify_center()
        .text_size(px(font_size * EMOJI_SCALE))
        .child(glyph)
}

fn field_input(state: &Entity<InputState>, id: &'static str) -> Input {
    Input::new(state)
        .id(id)
        .focus_bordered(false)
        .h(px(CONTROL_HEIGHT))
        .px(px(FIELD_PAD_X))
        .rounded(px(CONTROL_RADIUS))
        .border_color(rgb(LINE))
        .bg(rgb(CARD))
        .text_size(px(FONT_SIZE))
}

fn form_body() -> Div {
    div().w_full().flex().flex_col().flex_none().gap(px(GAP))
}

fn form_shell(
    scroll_id: &'static str,
    title: &'static str,
    body: impl IntoElement,
    actions: impl IntoElement,
) -> impl IntoElement {
    div()
        .flex_1()
        .min_h(px(0.))
        .flex()
        .flex_col()
        .child(
            content()
                .child(page_title(title))
                .child(
                    div()
                        .flex_1()
                        .min_h(px(0.))
                        .w_full()
                        .overflow_hidden()
                        .child(
                            form_body()
                                .id(scroll_id)
                                .size_full()
                                .overflow_y_scroll()
                                .child(body),
                        ),
                )
                .child(div().flex_none().child(actions)),
        )
        .child(footer_bar(None))
}

fn page_title(text: &'static str) -> impl IntoElement {
    div()
        .flex_none()
        .text_size(px(TITLE_SIZE))
        .font_weight(FontWeight::BOLD)
        .child(text)
}

fn hint(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(px(SMALL_SIZE))
        .text_color(rgb(MUTED))
        .child(text.into())
}

fn error_text(message: String) -> Div {
    div()
        .flex_none()
        .text_size(px(ERROR_SIZE))
        .text_color(rgb(DANGER))
        .child(message)
}

fn device_row(label: &'static str) -> impl IntoElement {
    div()
        .flex_none()
        .h(px(CONTROL_HEIGHT))
        .rounded(px(CONTROL_RADIUS))
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(CARD))
        .flex()
        .flex_row()
        .items_center()
        .px(px(SELECT_PAD_X))
        .gap(px(SELECT_GAP))
        .child(emoji(copy::DEVICE_ICON, FONT_SIZE))
        .child(
            div()
                .flex_1()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(label),
        )
        .child(copy::CHEVRON)
}

fn card(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .rounded(px(CONTROL_RADIUS))
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(CARD))
}

fn method_card(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    card(id)
        .px(px(PRESET_PAD_X))
        .py(px(METHOD_PAD_Y))
        .text_size(px(SMALL_SIZE))
        .child(label.into())
}

#[derive(Clone, Copy)]
enum Tone {
    Primary,
    Secondary,
}

fn btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    tone: Tone,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .h(px(CONTROL_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(CONTROL_RADIUS))
        .font_weight(FontWeight(650.))
        .child(label.into());
    let base = match tone {
        Tone::Primary => base.bg(rgb(CHROME)).text_color(rgb(WHITE)),
        Tone::Secondary => base
            .bg(rgb(CARD))
            .text_color(rgb(TEXT))
            .border_1()
            .border_color(rgb(LINE)),
    };
    if enabled {
        base.cursor_pointer().on_click(on_click)
    } else {
        base.opacity(DISABLED_OPACITY)
    }
}

fn bottom_row(back: Stateful<Div>, primary: Stateful<Div>) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .gap(px(GAP))
        .child(back.flex_none().w(px(BACK_BUTTON_WIDTH)))
        .child(primary.flex_1())
}

fn back_primary_row(
    back_id: &'static str,
    primary: &'static str,
    enabled: bool,
    cx: &mut Context<CompactPage>,
    on_primary: impl Fn(&mut CompactPage, &ClickEvent, &mut Window, &mut Context<CompactPage>)
        + 'static,
) -> impl IntoElement {
    bottom_row(
        btn(
            back_id,
            copy::BACK,
            Tone::Secondary,
            enabled,
            cx.listener(|this, _, _, cx| {
                this.app.back_from_wizard();
                cx.notify();
            }),
        ),
        btn(
            "wizard-primary",
            primary,
            Tone::Primary,
            enabled,
            cx.listener(on_primary),
        ),
    )
}
