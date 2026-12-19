//! gpui-kit provider: compact window, Apple ID connect / quit.

use std::time::Duration;

use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::{
    div, px, relative, rgb, size, svg, AnyElement, App, AppContext, Bounds, ClickEvent,
    ClipboardItem, Context, Div, ElementId, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, QuitMode, Render, SharedString, Stateful, StatefulInteractiveElement, Styled,
    TaskExt, TimedTransformation, TitlebarOptions, Transformation, Window,
    WindowBackgroundAppearance, WindowBounds, WindowOptions,
};
use muxdrome_core::TwoFactorCallbackResponse;

use crate::common::app::{GuiApp, Screen, WINDOW_WIDTH};
use crate::common::copy;
use crate::common::icons;
use crate::common::interact::Prompt;
use crate::common::status::{devices_on_worker, doctor_report, doctor_rows_text, snapshot_on_worker};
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
    password_visible: bool,
    clear_password_on_render: bool,
    was_waiting_password_retry: bool,
    anisette_input: Entity<InputState>,
    code_input: Entity<InputState>,
    doctor_input: Entity<TextareaState>,
    doctor_display_text: String,
    doctor_copied: bool,
    doctor_copy_generation: u64,
    synced_login_email: Option<String>,
    synced_anisette_draft: Option<String>,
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
            password_visible: false,
            clear_password_on_render: false,
            was_waiting_password_retry: false,
            anisette_input: cx.new(|cx| InputState::new(window, cx)),
            code_input: cx.new(|cx| {
                let mut input = InputState::new(window, cx);
                input.set_placeholder(copy::CODE_PLACEHOLDER, window, cx);
                input
            }),
            doctor_input: cx.new(|cx| TextareaState::new(window, cx)),
            doctor_display_text: String::new(),
            doctor_copied: false,
            doctor_copy_generation: 0,
            synced_login_email: None,
            synced_anisette_draft: None,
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
        self.refresh_devices(cx);
    }

    fn flash_doctor_copy(&mut self, cx: &mut Context<Self>) {
        self.doctor_copied = true;
        self.doctor_copy_generation = self.doctor_copy_generation.wrapping_add(1);
        let generation = self.doctor_copy_generation;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            this.update(cx, |this, cx| {
                if this.doctor_copy_generation == generation {
                    this.doctor_copied = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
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

    fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        if !self.app.begin_device_refresh() {
            return;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { devices_on_worker().await })
                .await;
            this.update(cx, |this, cx| {
                this.app.finish_device_refresh(result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn start_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let email = self.email_input.read(cx).value().to_string();
        let password = self.password_input.read(cx).value().to_string();
        if self.app.waiting_password_retry() {
            if self.app.submit_password_retry(password.clone()) {
                self.mask_password_field(window, cx);
            } else if password.is_empty() {
                crate::chrome::shake(window);
            }
            cx.notify();
            return;
        }
        let missing_password = password.is_empty();
        let Some(bridge) = self.app.begin_login(email, password) else {
            if missing_password {
                crate::chrome::shake(window);
            }
            cx.notify();
            return;
        };
        self.mask_password_field(window, cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::common::account::connect_on_worker(bridge).await })
                .await;
            this.update(cx, |this, cx| {
                this.app.finish_connect(result);
                this.clear_password_on_render = true;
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
                    cx.notify();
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
        if self.clear_password_on_render {
            self.reset_password_field(window, cx);
            self.clear_password_on_render = false;
        }
        let waiting_password_retry = self.app.waiting_password_retry();
        if waiting_password_retry && !self.was_waiting_password_retry {
            self.reset_password_field(window, cx);
        }
        self.was_waiting_password_retry = waiting_password_retry;

        match self.app.screen {
            Screen::Login => {
                self.synced_anisette_draft = None;
                // Push the account email only when the wizard changes it.
                // Comparing against the live field would wipe each keystroke.
                if !self.app.login_connecting()
                    && self.synced_login_email.as_deref() != Some(self.app.login_email.as_str())
                {
                    let email = self.app.login_email.clone();
                    self.email_input
                        .update(cx, |input, cx| input.set_value(email.clone(), window, cx));
                    self.synced_login_email = Some(email);
                }
            }
            Screen::Anisette => {
                self.synced_login_email = None;
                if self.synced_anisette_draft.as_deref() != Some(self.app.anisette_draft.as_str()) {
                    let url = self.app.anisette_draft.clone();
                    self.anisette_input
                        .update(cx, |input, cx| input.set_value(url.clone(), window, cx));
                    self.synced_anisette_draft = Some(url);
                }
            }
            _ => {
                self.synced_login_email = None;
                self.synced_anisette_draft = None;
            }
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
            Screen::Doctor => root.child(self.doctor(window, cx)),
            Screen::ConfirmDisconnect => root.child(self.confirm(cx)),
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
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.app.toggle_doctor_menu();
                        this.doctor_copied = false;
                        cx.notify();
                    })),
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
        let device_icon = self.app.device_row_icon();
        let account = self.app.account_footer();
        let device_row = device_row(device, device_icon).on_click(cx.listener(|this, _, _, cx| {
            if this.app.toggle_device_dropdown() {
                this.refresh_devices(cx);
            }
            cx.notify();
        }));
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
                cx.listener(|this, _, window, cx| {
                    if this.app.account_on() {
                        this.app.click_on();
                    } else {
                        this.app.open_connect_wizard();
                    }
                    this.sync_window_size(window);
                    cx.notify();
                }),
            );
        let mut main = content()
            .relative()
            .child(self.toggle(on, cx))
            .child(device_row)
            .child(self.drop_area(on, cx));
        if self.app.device_dropdown_open {
            main = main.child(self.device_dropdown(cx));
        }
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(main)
            .child(footer_bar(Some(entry.into_any_element())))
    }

    fn doctor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap(px(GAP))
            .p(px(CONTENT_PAD_X));

        if let Some(snapshot) = &self.app.snapshot {
            let report = doctor_report(snapshot);
            let display_text = doctor_rows_text(snapshot);
            if self.doctor_display_text != display_text {
                self.doctor_display_text = display_text.clone();
                self.doctor_input.update(cx, |input, cx| {
                    input.set_value(display_text, window, cx);
                });
            }
            let header = div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(page_title("Doctor"))
                .child(
                    div()
                        .id("doctor-copy")
                        .w(px(24.))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(
                            svg()
                                .data(icons::COPY)
                                .w(px(SMALL_SIZE))
                                .h(px(SMALL_SIZE))
                                .text_color(rgb(if self.doctor_copied {
                                    SUCCESS
                                } else {
                                    MUTED
                                })),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(report.clone()));
                            this.flash_doctor_copy(cx);
                        })),
                );
            body = body.child(header).child(
                Textarea::new(&self.doctor_input)
                    .h(px(220.))
                    .readonly(true)
                    .appearance(false)
                    .bordered(false)
                    .text_size(px(SMALL_SIZE)),
            );
        } else {
            body = body
                .child(page_title("Doctor"))
                .child(hint(if self.app.loading {
                    "Loading…"
                } else {
                    copy::LOAD_ERROR
                }));
        }
        body
    }

    fn device_dropdown(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let unavailable = self
            .app
            .device_search_error
            .is_some()
            || self
                .app
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| !snapshot.usbmuxd_reachable);
        let searching = self.app.devices_loading || !self.app.device_list_loaded;
        let mut panel = div()
            .id("device-dropdown")
            .absolute()
            .top(px(
                CONTENT_PAD_Y + TOGGLE_HEIGHT + GAP + CONTROL_HEIGHT + GAP,
            ))
            .left(px(CONTENT_PAD_X))
            .right(px(CONTENT_PAD_X))
            .rounded(px(CONTROL_RADIUS))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(CARD))
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(2.));

        if !self.app.devices.is_empty() {
            for (index, device) in self.app.devices.iter().take(10).enumerate() {
                let udid = device.udid.clone();
                let selected = self.app.selected_device.as_deref() == Some(&device.udid);
                let description =
                    format!("{}：{} · {}", device.name, device.model, device.connection);
                let row = div()
                    .id(("device-option", index))
                    .flex_none()
                    .h(px(46.))
                    .rounded(px(CONTROL_RADIUS - 2.))
                    .px(px(SELECT_PAD_X))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(SELECT_GAP))
                    .child(device_icon(device.kind_icon, SMALL_SIZE))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .justify_center()
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(SMALL_SIZE))
                                    .child(description),
                            )
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(SMALL_SIZE))
                                    .text_color(rgb(MUTED))
                                    .child(device.udid.clone()),
                            ),
                    )
                    .child(if selected { hint("✓") } else { hint("") })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.app.select_device(&udid);
                        cx.notify();
                    }));
                panel = panel.child(row);
            }
            return panel;
        }
        let title = if unavailable {
            copy::DEVICE_SEARCH_UNAVAILABLE
        } else if searching {
            copy::DEVICE_SEARCHING
        } else {
            copy::DEVICE_WAITING
        };
        let message = if unavailable {
            self.app
                .device_search_error
                .clone()
                .unwrap_or_else(|| copy::DEVICE_SEARCH_ERROR.into())
        } else {
            copy::DEVICE_SEARCH_HINT.into()
        };
        panel = panel.h(px(68.)).px(px(SELECT_PAD_X)).flex_row().items_center();
        if !unavailable {
            panel = panel.child(preset_spinner("device-search"));
        }
        panel.child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(hint(title))
                .child(
                    div()
                        .text_size(px(SMALL_SIZE))
                        .text_color(rgb(MUTED))
                        .child(message),
                ),
        )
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
                cx.listener(move |this, _, window, cx| {
                    if on {
                        this.app.click_on();
                    } else {
                        this.app.open_connect_wizard();
                    }
                    this.sync_window_size(window);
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
        if on || self.app.device_dropdown_open {
            copy::DROP_IPA
                .lines()
                .fold(area, |area, line| area.child(line))
        } else {
            area.child(copy::ACCOUNT_DISCONNECTED)
                .child(copy::CLICK_TO_CONNECT)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.app.open_connect_wizard();
                        this.sync_window_size(window);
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

    fn login(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connecting = self.app.login_connecting();
        form_shell(
            "login-scroll",
            copy::CONNECT_TITLE,
            form_body()
                .child(labeled(
                    copy::APPLE_ID,
                    field_input(&self.email_input, "apple-id-email"),
                ))
                .child(labeled(copy::PASSWORD, self.password_field(cx)))
                .child(if connecting {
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
                    !connecting,
                    cx.listener(|this, _, window, cx| {
                        if this.app.busy {
                            this.app.cancel_connect();
                        } else {
                            this.app.back_from_wizard();
                        }
                        this.reset_password_field(window, cx);
                        cx.notify();
                    }),
                ),
                btn(
                    "login-submit",
                    if connecting {
                        copy::CONNECTING
                    } else {
                        copy::LOGIN
                    },
                    Tone::Primary,
                    !connecting,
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
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SELECT_GAP))
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(copy::anisette_host(url)),
                )
                .child(anisette_mark(url, self.app.anisette_check(url)));
            if selected {
                preset = preset
                    .border_color(rgb(CHROME))
                    .font_weight(FontWeight(650.));
            }
            let checking = self.app.anisette_checking();
            presets = presets.child(if checking {
                preset
            } else {
                preset.on_click(cx.listener(move |this, _, window, cx| {
                    this.app.fill_anisette(value.clone());
                    this.anisette_input
                        .update(cx, |input, cx| input.set_value(value.clone(), window, cx));
                    cx.notify();
                }))
            });
        }
        let body = form_body()
            .child(if let Some(error) = self.app.error.clone() {
                error_text(error).into_any_element()
            } else {
                hint(copy::ANISETTE_HINT).into_any_element()
            })
            .child(labeled(
                copy::URL,
                field_input(&self.anisette_input, "anisette-url"),
            ))
            .child(labeled(copy::SUGGESTED, presets));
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
                anisette_continue(self.app.anisette_checking(), cx),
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
            .child(labeled(
                copy::CODE,
                field_input(&self.code_input, "two-factor-code"),
            ));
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
            let mut methods = div().w_full().flex().flex_col().gap(px(GAP));
            if let Some(params) = params.as_ref() {
                if params.can_send_devices {
                    methods = methods.child(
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
                    methods = methods.child(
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
            body = body.child(labeled(copy::SEND_ANOTHER_WAY, methods));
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

fn anisette_mark(url: &str, result: Option<bool>) -> AnyElement {
    match result {
        Some(true) => emoji(copy::ANISETTE_OK, SMALL_SIZE).into_any_element(),
        Some(false) => emoji(copy::ANISETTE_FAIL, SMALL_SIZE).into_any_element(),
        None => preset_spinner(url).into_any_element(),
    }
}

fn preset_spinner(url: &str) -> impl IntoElement {
    svg()
        .path("icons/loader-circle.svg")
        .w(px(SMALL_SIZE))
        .h(px(SMALL_SIZE))
        .flex_none()
        .text_color(rgb(MUTED))
        .with_timed_transformation(TimedTransformation::rotation(
            Duration::from_millis(800),
            Transformation::default(),
        ))
        .id(SharedString::from(format!("anisette-spin-{url}")))
}

fn emoji(glyph: &'static str, font_size: f32) -> Div {
    div()
        .flex_none()
        .w(px(font_size * EMOJI_ADVANCE))
        .flex()
        .justify_center()
        .text_size(px(font_size * EMOJI_SCALE))
        .child(glyph)
}

fn device_icon(kind: &'static str, size: f32) -> AnyElement {
    if kind == "iPad" {
        svg()
            .data(icons::IPAD)
            .w(px(size))
            .h(px(size))
            .flex_none()
            .text_color(rgb(MUTED))
            .into_any_element()
    } else {
        emoji(kind, size).into_any_element()
    }
}

impl CompactPage {
    fn password_field(&self, cx: &mut Context<Self>) -> Input {
        let visible = self.password_visible;
        field_input(&self.password_input, "apple-id-password")
            .disabled(self.app.login_connecting())
            .suffix(
                div()
                    .id("password-visibility")
                    .w(px(PASSWORD_TOGGLE_WIDTH))
                    .h(px(CONTROL_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.app.login_connecting() {
                            return;
                        }
                        this.password_visible = !this.password_visible;
                        let masked = !this.password_visible;
                        this.password_input.update(cx, |input, cx| {
                            input.set_masked(masked, window, cx);
                        });
                        cx.notify();
                    }))
                    .child(
                        svg()
                            .data(if visible { icons::EYE_OFF } else { icons::EYE })
                            .w(px(EYE_ICON_SIZE))
                            .h(px(EYE_ICON_SIZE))
                            .flex_none()
                            .text_color(rgb(MUTED)),
                    ),
            )
    }

    fn reset_password_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.password_visible = false;
        self.password_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.set_masked(true, window, cx);
        });
    }

    fn mask_password_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.password_visible = false;
        self.password_input
            .update(cx, |input, cx| input.set_masked(true, window, cx));
    }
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

fn field_label(text: impl Into<SharedString>) -> Div {
    hint(text)
        .pl(px(FIELD_LABEL_PAD_X))
        .line_height(relative(FIELD_LABEL_LINE_HEIGHT))
}

fn labeled(text: impl Into<SharedString>, control: impl IntoElement) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(FIELD_LABEL_GAP))
        .child(field_label(text))
        .child(control)
}

fn error_text(message: String) -> Div {
    div()
        .flex_none()
        .text_size(px(ERROR_SIZE))
        .text_color(rgb(DANGER))
        .child(message)
}

fn device_row(label: String, icon: &'static str) -> Stateful<Div> {
    div()
        .id("device-dropdown-trigger")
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
        .child(device_icon(icon, FONT_SIZE))
        .child(
            div()
                .flex_1()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(label),
        )
        .child(chevron())
        .cursor_pointer()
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

fn anisette_continue(checking: bool, cx: &mut Context<CompactPage>) -> Stateful<Div> {
    let mut label = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(SELECT_GAP));
    if checking {
        label = label.child(spinner());
    }
    let base = div()
        .id("anisette-continue")
        .h(px(CONTROL_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(CONTROL_RADIUS))
        .font_weight(FontWeight(650.))
        .bg(rgb(CHROME))
        .text_color(rgb(WHITE))
        .child(label.child(copy::CONTINUE));
    if checking {
        base
    } else {
        base.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
            let url = this.anisette_input.read(cx).value().to_string();
            this.app.anisette_draft = url;
            this.app.submit_anisette();
            cx.notify();
        }))
    }
}

fn chevron() -> impl IntoElement {
    svg()
        .data(icons::CHEVRON_DOWN)
        .w(px(CHEVRON_SIZE))
        .h(px(CHEVRON_SIZE))
        .flex_none()
        .text_color(rgb(MUTED))
}

fn spinner() -> impl IntoElement {
    svg()
        .path("icons/loader-circle.svg")
        .w(px(SPINNER_SIZE))
        .h(px(SPINNER_SIZE))
        .flex_none()
        .text_color(rgb(WHITE))
        .with_timed_transformation(TimedTransformation::rotation(
            Duration::from_millis(800),
            Transformation::default(),
        ))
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
