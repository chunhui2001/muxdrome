//! gpui-kit provider: compact window, Apple ID connect / quit.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use gpui_kit::base::{SelectableText, TextSelectionHandle};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{
    div, px, relative, rgb, size, svg, AnyElement, AnyWindowHandle, App, AppContext, Bounds,
    ClickEvent, ClipboardItem, Context, CursorStyle, Div, ElementId, Entity, ExternalPaths,
    FontWeight, HighlightStyle, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, PathPromptOptions, Pixels, Point, QuitMode, Render, ScrollHandle, SharedString,
    Stateful, StatefulInteractiveElement, Styled, TaskExt, TimedTransformation, TitlebarOptions,
    Transformation, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions,
};
use muxdrome_core::TwoFactorCallbackResponse;

use crate::common::app::{GuiApp, Screen, WINDOW_WIDTH};
use crate::common::copy;
use crate::common::icons;
use crate::common::interact::{GuiBridge, Prompt};
use crate::common::ipa::{format_file_size, inspect_ipa_on_worker, truncate_path_head};
use crate::common::logging;
use crate::common::signing::sign_ipa_on_worker;
use crate::common::status::{
    certs_on_worker, devices_on_worker, doctor_report, snapshot_on_worker, status_rows,
};
use crate::common::style::*;

pub fn run() -> anyhow::Result<()> {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            if let Err(err) = cx
                .text_system()
                .add_fonts(vec![Cow::Borrowed(crate::common::log_font::BYTES)])
            {
                log::warn!("could not register log font: {err}");
            }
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
                    is_resizable: true,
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
    doctor_copied: bool,
    doctor_copy_generation: u64,
    synced_login_email: Option<String>,
    synced_anisette_draft: Option<String>,
    /// Device row shake animation progress, 1.0 → 0.0.
    device_shake: f32,
    log_window: Option<AnyWindowHandle>,
    _copy_shortcut_subscription: gpui_kit::Subscription,
}

impl CompactPage {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let copy_shortcut_subscription = cx.observe_keystrokes(|this, event, window, cx| {
            let modifiers = event.keystroke.modifiers;
            if this.app.screen != Screen::IpaPreview
                || this.app.sign_error.is_none()
                || !event.keystroke.key.eq_ignore_ascii_case("c")
                || !(modifiers.control || modifiers.platform)
            {
                return;
            }

            let selected = gpui_kit::base::TextSelection::selected_text(window, cx);
            if !selected.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(selected));
            }
        });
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
            doctor_copied: false,
            doctor_copy_generation: 0,
            synced_login_email: None,
            synced_anisette_draft: None,
            device_shake: 0.0,
            log_window: None,
            _copy_shortcut_subscription: copy_shortcut_subscription,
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

    fn start_device_shake(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let keep = this
                .update(cx, |this, cx| {
                    if this.device_shake > 0.0 {
                        this.device_shake = (this.device_shake - 0.08).max(0.0);
                        cx.notify();
                        true
                    } else {
                        false
                    }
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

    fn choose_ipa(&mut self, cx: &mut Context<Self>) {
        if self.app.busy {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose an IPA file".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(Some(paths))) => match paths.as_slice() {
                        [path] => {
                            this.select_ipa(path.clone(), cx);
                        }
                        [] => this
                            .app
                            .report_ipa_error("The file picker returned no file path".into()),
                        _ => this.app.report_ipa_error(copy::ONE_IPA_AT_A_TIME.into()),
                    },
                    Ok(Ok(None)) => {}
                    Ok(Err(error)) => this.app.report_ipa_error(error.to_string()),
                    Err(error) => this.app.report_ipa_error(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn select_ipa(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.app.select_ipa_path(path.clone()) {
            cx.notify();
            return;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = inspect_ipa_on_worker(path.clone()).await;
            this.update(cx, |this, cx| {
                this.app.finish_ipa_inspection(&path, result);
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
        if self.app.signing {
            if self.app.submit_sign_password(password.clone()) {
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
        self.spawn_connect(bridge, cx);
    }

    fn spawn_connect(&mut self, bridge: GuiBridge, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::common::account::connect_on_worker(bridge).await })
                .await;
            this.update(cx, |this, cx| {
                this.app.finish_connect(result);
                this.clear_password_on_render = !this.app.should_keep_login_password();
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

    fn start_sign(&mut self, cx: &mut Context<Self>) {
        let (progress_tx, progress_rx) = mpsc::channel();
        let Some((path, udid, bridge)) = self.app.begin_sign(progress_rx) else {
            return;
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { sign_ipa_on_worker(path, udid, bridge, progress_tx).await })
                .await;
            this.update(cx, |this, cx| {
                if let Some(path) = this.app.finish_sign(result) {
                    this.select_ipa(path, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn start_install(&mut self, cx: &mut Context<Self>) {
        use crate::common::app::InstallRequest;
        let (progress_tx, progress_rx) = mpsc::channel();
        match self.app.begin_install(progress_rx) {
            InstallRequest::Start(path, udid) => {
                cx.notify();
                cx.spawn(async move |this, cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move {
                            crate::common::install::install_ipa_on_worker(path, udid, progress_tx)
                                .await
                        })
                        .await;
                    this.update(cx, |this, cx| {
                        this.app.finish_install(result);
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            InstallRequest::NeedDevice => {
                self.device_shake = 1.0;
                self.start_device_shake(cx);
                cx.notify();
            }
            InstallRequest::Unavailable => {}
        }
    }

    fn open_logs(&mut self, cx: &mut Context<Self>) {
        self.app.close_menu();
        if let Some(handle) = self.log_window.as_ref() {
            if handle
                .update(cx, |_, window, _cx| {
                    window.activate_window();
                })
                .is_ok()
            {
                return;
            }
        }
        let bounds = Bounds::centered(None, size(px(LOG_WINDOW_WIDTH), px(LOG_WINDOW_HEIGHT)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(copy::LOGS_TITLE.into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            app_owns_titlebar_drag: true,
            is_resizable: true,
            is_minimizable: false,
            window_min_size: Some(size(px(LOG_WINDOW_MIN_WIDTH), px(LOG_WINDOW_MIN_HEIGHT))),
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let task = gpui_kit::open_window(options, cx, |window, cx| {
            #[cfg(target_os = "macos")]
            window.set_native_titlebar_visibility(false);
            crate::chrome::apply_log_window_chrome(
                window,
                WINDOW_RADIUS,
                LOG_WINDOW_MIN_WIDTH,
                LOG_WINDOW_MIN_HEIGHT,
            );
            cx.new(|cx| LogPage::new(window, cx))
        });
        cx.spawn(async move |this, cx| match task.await {
            Ok((handle, _)) => {
                let _ = this.update(cx, |this, _cx| {
                    this.log_window = Some(handle);
                });
            }
            Err(err) => log::error!("could not open log window: {err}"),
        })
        .detach();
    }

    fn close_log_window(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.log_window.take() {
            let _ = handle.update(cx, |_, window, _cx| {
                window.remove_window();
            });
        }
    }

    fn sync_window_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let height = self.app.window_height();
        if (height - self.last_height).abs() > f32::EPSILON {
            window.defer(cx, move |window, _| {
                window.resize(size(px(WINDOW_WIDTH), px(height)));
            });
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
        self.sync_window_size(window, cx);

        let screen = self.app.screen;
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(WINDOW_RADIUS))
            .border_x(px(WINDOW_BORDER_WIDTH))
            .border_b(px(WINDOW_BORDER_WIDTH))
            .border_t(px(WINDOW_BORDER_TOP_WIDTH))
            .border_color(rgb(SOFT_BLACK))
            .bg(rgb(BODY))
            .text_color(rgb(TEXT))
            .text_size(px(FONT_SIZE))
            .line_height(relative(LINE_HEIGHT))
            .child(self.titlebar(cx));

        root = match screen {
            Screen::Home => root.child(self.home(cx)),
            Screen::IpaPreview => root.child(self.ipa_preview(cx)),
            Screen::Doctor => root.child(self.doctor(cx)),
            Screen::Certs => root.child(self.certs(cx)),
            Screen::About => root.child(self.about(cx)),
            Screen::ConfirmDisconnect => root.child(self.confirm(cx)),
            Screen::Login => root.child(self.login(cx)),
            Screen::Anisette => root.child(self.anisette(cx)),
            Screen::TwoFactor => root.child(self.two_factor(cx)),
        };
        // Overlay the hamburger menu dropdown when open
        if self.app.menu_open {
            root = root
                .child(self.menu_dismiss_overlay(cx))
                .child(self.menu_dropdown(cx))
                .child(self.hamburger_overlay(cx));
        }
        // Overlay the revoke confirmation dialog when open
        if let Some(index) = self.app.revoke_confirm {
            if let Some(cert) = self.app.certs.get(index) {
                root = root.child(self.revoke_confirm_dialog(cert, index, cx));
            }
        }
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
            .bg(rgb(SOFT_BLACK))
            .text_color(rgb(WHITE))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, window, _| {
                    window.start_window_move();
                }),
            )
            .child(
                div()
                    .h(px(BAR_HEIGHT))
                    .pt(px(MENU_BUTTON_TOP))
                    .ml(px(MENU_LEFT))
                    .mr(px(MENU_SHIFT_X))
                    .child(self.hamburger_button(cx, false)),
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
                    .h(px(BAR_HEIGHT))
                    .flex()
                    .flex_row()
                    .justify_end()
                    .items_center()
                    .child(
                        svg()
                            .data(icons::X)
                            .w(px(BAR_ICON_SIZE))
                            .h(px(BAR_ICON_SIZE))
                            .text_color(rgb(WHITE)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_log_window(cx);
                            window.remove_window();
                        }),
                    ),
            )
    }

    fn home(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.app.account_on();
        let device_row = self.device_selector_row(cx);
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
                cx.listener(|this, _, window, cx| {
                    if this.app.account_on() {
                        this.app.click_on();
                    } else {
                        this.app.open_connect_wizard();
                    }
                    this.sync_window_size(window, cx);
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

    fn device_selector_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let label = self.app.device_row_label();
        let label_color = if label == copy::NO_DEVICE_SELECTED {
            OFF_GRAY
        } else {
            TEXT
        };
        let shake_offset = if self.device_shake > 0.0 {
            (self.device_shake * std::f32::consts::PI * 4.0).sin() * 4.0 * self.device_shake
        } else {
            0.0
        };
        let row = device_row(label, self.app.device_row_icon(), label_color, shake_offset);
        if self.app.busy {
            row.opacity(DISABLED_OPACITY)
        } else {
            row.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                if !this.app.busy && this.app.toggle_device_dropdown() {
                    this.refresh_devices(cx);
                }
                cx.notify();
            }))
        }
    }

    fn ipa_preview(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.app.install_success {
            return self.install_success_view(cx);
        }
        let on = self.app.account_on();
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
                cx.listener(|this, _, window, cx| {
                    this.app.click_on();
                    this.sync_window_size(window, cx);
                    cx.notify();
                }),
            );
        let controls = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .child(self.toggle(on, cx))
            .child(self.device_selector_row(cx))
            .child(self.ipa_file_card(cx));
        let show_sign_button = self
            .app
            .ipa_inspection
            .as_ref()
            .is_some_and(|inspection| !inspection.signed);
        let show_install_button = self.app.can_install_ipa();
        let controls = div()
            .w_full()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(GAP))
            .child(controls);
        let mut main = content().relative().pb(px(0.)).child(controls);
        if let Some(error) = self.app.sign_error.as_deref() {
            main = main.child(
                div()
                    .flex_none()
                    .w_full()
                    .text_size(px(SMALL_SIZE))
                    .line_height(relative(LINE_HEIGHT))
                    .text_color(rgb(DANGER))
                    .child(SelectableText::new("sign-error", error.to_string())),
            );
        }
        if let Some(error) = self.app.install_error.as_deref() {
            main = main.child(
                div()
                    .flex_none()
                    .w_full()
                    .text_size(px(SMALL_SIZE))
                    .line_height(relative(LINE_HEIGHT))
                    .text_color(rgb(DANGER))
                    .child(SelectableText::new("install-error", error.to_string())),
            );
        }
        if self.app.installing {
            main = main.child(self.install_progress_view());
        } else if show_sign_button {
            main = main.child(sign_ipa_button(
                self.app.signing,
                self.app.can_sign_ipa(),
                cx,
            ));
        } else if show_install_button {
            main = main.child(install_ipa_button(self.app.can_install_ipa(), cx));
        }
        // 8px breathing room above the footer: below the action button when
        // one is shown, otherwise below the preview controls.
        main = main.child(div().h(px(8.)).flex_none());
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

    fn install_success_view(&self, cx: &mut Context<Self>) -> Div {
        let account = self.app.account_footer();
        let entry = div()
            .id("account-entry")
            .flex_1()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(FOOTER_GAP))
            .child(emoji(copy::ACCOUNT_ICON, SMALL_SIZE))
            .child(div().flex_1().child(account));
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(
                div()
                    .id("install-success-dismiss")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(GAP))
                    .p(px(CONTENT_PAD_X))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.app.dismiss_install_success();
                        cx.notify();
                    }))
                    .child(emoji("✅", 48.0))
                    .child(
                        div()
                            .text_size(px(FONT_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(SUCCESS))
                            .child(copy::INSTALL_SUCCESS),
                    ),
            )
            .child(footer_bar(Some(entry.into_any_element())))
    }

    fn ipa_file_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.app.selected_ipa.as_ref();
        let file_name = path
            .and_then(|path| path.file_name().or(Some(path.as_os_str())))
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "IPA file".into());
        let path_text = path
            .map(|path| {
                truncate_path_head(
                    path,
                    WINDOW_WIDTH
                        - CONTENT_PAD_X * 2.0
                        - IPA_CARD_PADDING * 2.0
                        - CARD_BORDER_WIDTH * 2.0,
                    SMALL_SIZE,
                )
            })
            .unwrap_or_default();
        let size = self
            .app
            .ipa_inspection
            .as_ref()
            .map(|inspection| format_file_size(inspection.size_bytes))
            .unwrap_or_else(|| "—".into());
        let header = div().flex().flex_row().items_center().gap(px(4.)).child(
            div()
                .flex_1()
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if self.app.signing { OFF_GRAY } else { TEXT }))
                .child(file_name),
        );
        let header = if self.app.selected_ipa.is_some() {
            let clear_button = div()
                .id("clear-ipa")
                .w(px(20.))
                .h(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(CONTROL_RADIUS))
                .child(
                    svg()
                        .data(icons::X)
                        .w(px(SMALL_SIZE))
                        .h(px(SMALL_SIZE))
                        .text_color(rgb(MUTED)),
                );
            let clear_button = if self.app.busy {
                clear_button.opacity(DISABLED_OPACITY)
            } else if self.app.device_dropdown_open {
                clear_button
            } else {
                clear_button
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.app.device_dropdown_open && !this.app.busy {
                            this.app.clear_ipa();
                            cx.notify();
                        }
                    }))
            };
            header.child(clear_button)
        } else {
            header
        };
        let metadata = div()
            .mt(px(8.))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .text_size(px(SMALL_SIZE))
            .child(div().text_color(rgb(MUTED)).child(size));
        let metadata = if let Some(inspection) = &self.app.ipa_inspection {
            let (status, color) = if inspection.signed {
                ("Signed", SUCCESS)
            } else {
                ("Unsigned", MUTED)
            };
            metadata.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(color))
                    .child(status),
            )
        } else {
            metadata
        };
        let card = div()
            .id("ipa-file-card")
            .rounded(px(DROP_RADIUS))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(CARD))
            .p(px(IPA_CARD_PADDING))
            .flex()
            .flex_col()
            .child(header)
            .child(
                div()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(SMALL_SIZE))
                    .text_color(rgb(MUTED))
                    .mt(px(2.))
                    .child(path_text),
            )
            .child(metadata);
        let card = if let Some(error) = self.app.ipa_error.as_deref() {
            card.child(
                div()
                    .mt(px(6.))
                    .text_size(px(SMALL_SIZE))
                    .text_color(rgb(DANGER))
                    .child(error.to_string()),
            )
        } else {
            card
        };
        let choose_another = div()
            .id("choose-another-ipa")
            .mt(px(8.))
            .text_size(px(SMALL_SIZE))
            .text_color(rgb(if self.app.busy { MUTED } else { LINK }))
            .child("Choose another IPA");
        let choose_another = if self.app.busy {
            choose_another.opacity(DISABLED_OPACITY)
        } else if self.app.device_dropdown_open {
            choose_another
        } else {
            choose_another
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    if !this.app.device_dropdown_open && !this.app.busy {
                        this.choose_ipa(cx);
                    }
                }))
        };
        card.child(choose_another)
    }

    fn install_progress_view(&self) -> impl IntoElement {
        use crate::common::install::InstallProgress;

        let percent = match self.app.install_progress {
            Some(InstallProgress::Percent(p)) => Some(p),
            _ => None,
        };
        match percent {
            Some(p) => {
                let track_width = WINDOW_WIDTH - CONTENT_PAD_X * 2.0 - 40.0;
                let fill_width = track_width * (p as f32 / 100.0);
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .h(px(4.))
                            .rounded(px(2.))
                            .bg(rgb(LINE))
                            .child(
                                div()
                                    .w(px(fill_width))
                                    .h(px(4.))
                                    .rounded(px(2.))
                                    .bg(rgb(CHROME)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(SMALL_SIZE))
                            .text_color(rgb(MUTED))
                            .child(format!("{}%", p)),
                    )
            }
            None => div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(spinner(MUTED))
                .child(hint("Preparing…")),
        }
    }

    fn doctor(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap(px(GAP))
            .p(px(CONTENT_PAD_X));

        // Header with title and Back button
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(page_title("Info"))
            .child(
                div()
                    .id("doctor-back")
                    .pl(px(8.))
                    .py(px(4.))
                    .cursor_pointer()
                    .text_color(rgb(LINK))
                    .child(div().text_size(px(SMALL_SIZE)).child(copy::BACK))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.app.back_from_menu_page();
                        this.sync_window_size(window, cx);
                        cx.notify();
                    })),
            );
        body = body.child(header);

        if let Some(snapshot) = &self.app.snapshot {
            let report = doctor_report(snapshot);
            let rows = status_rows(snapshot);
            let row_count = rows.len();
            let mut display_text = String::new();
            let mut highlights = Vec::with_capacity(row_count);
            for (index, (name, value)) in rows.into_iter().enumerate() {
                let label_start = display_text.len();
                display_text.push_str(name);
                highlights.push((
                    label_start..display_text.len(),
                    HighlightStyle {
                        color: Some(rgb(MUTED).into()),
                        ..Default::default()
                    },
                ));
                display_text.push_str(": ");
                display_text.push_str(&value);
                if index + 1 < row_count {
                    display_text.push('\n');
                }
            }
            body = body.child(
                div()
                    .w_full()
                    .text_size(px(SMALL_SIZE))
                    .text_color(rgb(TEXT))
                    .child(
                        SelectableText::new("doctor-status", display_text).highlights(highlights),
                    ),
            );
            // Copy button at bottom left, aligned with content padding
            body = body.child(
                div().mt_auto().flex().flex_row().items_center().child(
                    div()
                        .id("doctor-copy")
                        .w(px(SMALL_SIZE))
                        .h(px(SMALL_SIZE))
                        .flex()
                        .items_center()
                        .justify_start()
                        .cursor_pointer()
                        .child(
                            svg()
                                .data(icons::COPY)
                                .w(px(SMALL_SIZE))
                                .h(px(SMALL_SIZE))
                                .text_color(rgb(if self.doctor_copied { SUCCESS } else { MUTED })),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(report.clone()));
                            this.flash_doctor_copy(cx);
                        })),
                ),
            );
        } else {
            body = body.child(hint(if self.app.loading {
                "Loading…"
            } else {
                copy::LOAD_ERROR
            }));
        }
        body
    }

    fn hamburger_button(&self, cx: &mut Context<Self>, overlay: bool) -> impl IntoElement {
        let edge = if self.app.menu_open {
            MENU_BORDER
        } else {
            SOFT_BLACK
        };
        let bw = MENU_BORDER_WIDTH;
        let inner_h = MENU_BUTTON_SIZE - bw;
        let mut button = div()
            .id(if overlay { "menu-overlay" } else { "menu" })
            .w(px(MENU_BUTTON_SIZE))
            .h(px(MENU_BUTTON_SIZE))
            .flex()
            .flex_col()
            .rounded(px(MENU_RADIUS))
            .bg(rgb(SOFT_BLACK))
            .child(div().w(px(MENU_BUTTON_SIZE)).h(px(bw)).bg(rgb(edge)))
            .child(
                div()
                    .w(px(MENU_BUTTON_SIZE))
                    .h(px(inner_h))
                    .flex()
                    .flex_row()
                    .child(div().w(px(bw)).h(px(inner_h)).bg(rgb(edge)))
                    .child(
                        div()
                            .flex_1()
                            .h(px(inner_h))
                            .flex()
                            .items_start()
                            .justify_center()
                            .pt(px(MENU_ICON_PAD_TOP))
                            .child(
                                svg()
                                    .data(icons::MENU)
                                    .w(px(BAR_ICON_SIZE))
                                    .h(px(BAR_ICON_SIZE))
                                    .text_color(rgb(WHITE)),
                            ),
                    )
                    .child(
                        div()
                            .w(px(bw))
                            .h(px(inner_h))
                            .flex()
                            .flex_col()
                            .child(div().w(px(bw)).flex_1().bg(rgb(edge)))
                            .child(div().w(px(bw)).h(px(MENU_RIGHT_CAP)).bg(rgb(SOFT_BLACK))),
                    ),
            );
        if overlay {
            button = button
                .absolute()
                .top(px(MENU_BUTTON_TOP))
                .left(px(MENU_LEFT));
        }
        // Overlay is the only click target while open, so the title-bar copy
        // does not toggle twice on the same click.
        if overlay || !self.app.menu_open {
            button = button.cursor_pointer().on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.app.toggle_menu();
                    this.doctor_copied = false;
                    cx.notify();
                }),
            );
        }
        button
    }

    fn hamburger_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        self.hamburger_button(cx, true)
    }

    fn menu_dismiss_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("menu-dismiss")
            .absolute()
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.app.close_menu();
                    this.doctor_copied = false;
                    cx.notify();
                }),
            )
    }

    fn menu_dropdown(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("hamburger-menu")
            .absolute()
            .top(px(MENU_DROPDOWN_TOP))
            .left(px(MENU_LEFT))
            .right(px(0.))
            .rounded(px(MENU_RADIUS))
            .border(px(MENU_BORDER_WIDTH))
            .border_color(rgb(MENU_BORDER))
            .bg(rgb(SOFT_BLACK))
            .text_color(rgb(WHITE))
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(Self::menu_item(
                cx,
                "menu-docker",
                copy::MENU_DOCKER,
                self.app.menu_doctor_enabled(),
                |this, _, cx| {
                    this.app.open_doctor();
                    cx.notify();
                },
            ))
            .child(Self::menu_item(
                cx,
                "menu-certs",
                copy::MENU_CERTS,
                self.app.menu_certs_enabled(),
                |this, window, cx| {
                    if this.app.open_certs() {
                        this.start_certs_refresh(cx);
                    }
                    this.sync_window_size(window, cx);
                    cx.notify();
                },
            ))
            .child(Self::menu_item(
                cx,
                "menu-logs",
                copy::MENU_LOGS,
                true,
                |this, _, cx| {
                    this.open_logs(cx);
                    cx.notify();
                },
            ))
            .child(Self::menu_item(
                cx,
                "menu-about",
                copy::MENU_ABOUT,
                self.app.menu_about_enabled(),
                |this, window, cx| {
                    this.app.open_about();
                    this.sync_window_size(window, cx);
                    cx.notify();
                },
            ))
    }

    fn menu_item(
        cx: &mut Context<Self>,
        id: &'static str,
        label: &'static str,
        enabled: bool,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let color = if enabled { WHITE } else { OFF_GRAY };
        let item = div()
            .id(id)
            .h(px(32.))
            .px(px(8.))
            .flex()
            .flex_row()
            .items_center()
            .child(
                div()
                    .text_size(px(FONT_SIZE))
                    .text_color(rgb(color))
                    .child(label),
            );
        if enabled {
            item.cursor_pointer()
                .hover(|style| style.bg(rgb(MENU_HOVER_BG)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    on_click(this, window, cx);
                }))
                .into_any_element()
        } else {
            item.into_any_element()
        }
    }

    fn about(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let text = copy::about_text();
        let title_end = copy::TITLE.len();
        let version_start = title_end + 1;
        let version_end = version_start + copy::VERSION.len();
        let description_start = version_end + 2;
        let highlights = vec![
            (
                0..title_end,
                HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            ),
            (
                version_start..version_end,
                HighlightStyle {
                    color: Some(rgb(MUTED).into()),
                    ..Default::default()
                },
            ),
            (
                description_start..text.len(),
                HighlightStyle {
                    color: Some(rgb(MUTED).into()),
                    ..Default::default()
                },
            ),
        ];
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap(px(GAP))
            .p(px(CONTENT_PAD_X))
            .child(
                div()
                    .w_full()
                    .text_size(px(SMALL_SIZE))
                    .text_color(rgb(TEXT))
                    .child(SelectableText::new("about-text", text).highlights(highlights)),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_start()
                    .child(
                        div()
                            .id("about-back")
                            .pl(px(8.))
                            .py(px(4.))
                            .cursor_pointer()
                            .text_color(rgb(LINK))
                            .child(div().text_size(px(SMALL_SIZE)).child(copy::BACK))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.app.back_from_menu_page();
                                this.sync_window_size(window, cx);
                                cx.notify();
                            })),
                    ),
            )
    }

    fn certs(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap(px(GAP))
            .p(px(CONTENT_PAD_X));

        body = body.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(page_title(copy::CERTS_TITLE))
                .child(
                    div()
                        .id("certs-back")
                        .pl(px(8.))
                        .py(px(4.))
                        .cursor_pointer()
                        .text_color(rgb(LINK))
                        .child(div().text_size(px(SMALL_SIZE)).child(copy::BACK))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.app.back_from_menu_page();
                            this.sync_window_size(window, cx);
                            cx.notify();
                        })),
                ),
        );

        if !self.app.account_on() {
            body = body.child(hint(copy::CERTS_CONNECT_HINT));
        } else if self.app.certs_loading {
            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(spinner(MUTED))
                    .child(hint(copy::CERTS_LOADING)),
            );
        } else if let Some(error) = &self.app.certs_error {
            body = body.child(error_text(error.clone()));
        } else if self.app.certs.is_empty() && self.app.certs_loaded {
            body = body.child(hint(copy::CERTS_EMPTY));
        } else {
            let mut list = div()
                .id("certs-list")
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(GAP));
            for (index, cert) in self.app.certs.iter().enumerate() {
                let local_mark = if cert.is_local { " ●" } else { "" };
                let card_text = format!(
                    "{}{}\n{}: {}\nMachine: {}\nSerial: {}",
                    cert.name,
                    local_mark,
                    copy::CERTS_TEAM,
                    cert.team_name,
                    cert.machine_name,
                    cert.serial_number
                );
                let revoking_this = self.app.revoking && self.app.revoke_confirm == Some(index);
                let revoke_enabled = !self.app.revoking && !revoking_this;
                let card = div()
                    .id(("cert-card", index))
                    .border_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(CARD))
                    .p(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .w_full()
                            .text_size(px(SMALL_SIZE))
                            .text_color(rgb(TEXT))
                            .child(SelectableText::new(("cert-text", index), card_text)),
                    )
                    .child(
                        div().flex().flex_row().justify_end().child(
                            div()
                                .id(("cert-revoke", index))
                                .pl(px(8.))
                                .py(px(4.))
                                .cursor_pointer()
                                .text_color(rgb(if revoke_enabled { DANGER } else { OFF_GRAY }))
                                .child(div().text_size(px(SMALL_SIZE)).child(copy::CERTS_REVOKE))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if revoke_enabled {
                                        this.app.request_revoke(index);
                                        cx.notify();
                                    }
                                })),
                        ),
                    );
                list = list.child(card);
            }
            body = body.child(list);
        }
        body
    }

    fn start_certs_refresh(&mut self, cx: &mut Context<Self>) {
        if !self.app.begin_certs_refresh() {
            return;
        }
        let bridge = self.app.bridge.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { certs_on_worker(bridge).await })
                .await;
            this.update(cx, |this, cx| {
                this.app.finish_certs_refresh(result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn start_revoke(&mut self, cx: &mut Context<Self>) {
        let Some(serial) = self.app.begin_revoke() else {
            cx.notify();
            return;
        };
        let bridge = self.app.bridge.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result =
                cx.background_executor()
                    .spawn(async move {
                        crate::common::status::revoke_cert_on_worker(serial, bridge).await
                    })
                    .await;
            this.update(cx, |this, cx| {
                this.app.finish_revoke(result);
                cx.notify();
                if !this.app.certs_loaded && this.app.screen == Screen::Certs && !this.app.revoking
                {
                    this.start_certs_refresh(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn revoke_confirm_dialog(
        &self,
        cert: &muxdrome_core::CertificateInfo,
        index: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let revoking = self.app.revoking;
        let serial_text = format!("Serial: {}", cert.serial_number);
        div()
            .id("revoke-confirm-overlay")
            .absolute()
            .size_full()
            .bg(rgb(SOFT_BLACK).opacity(0.4))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(200.))
                    .rounded(px(CONTROL_RADIUS))
                    .border_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(CARD))
                    .p(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(GAP))
                    .child(
                        div()
                            .text_size(px(TITLE_SIZE))
                            .font_weight(FontWeight::BOLD)
                            .child(copy::CERTS_REVOKE_CONFIRM_TITLE),
                    )
                    .child(hint(copy::CERTS_REVOKE_CONFIRM_HINT))
                    .child(
                        div()
                            .id(("revoke-serial-scroll", index))
                            .w_full()
                            .overflow_x_scroll()
                            .child(
                                div()
                                    .text_size(px(SMALL_SIZE))
                                    .text_color(rgb(MUTED))
                                    .child(SelectableText::new(
                                        ("revoke-serial-text", index),
                                        serial_text,
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(GAP))
                            .child(
                                btn(
                                    "revoke-confirm",
                                    if revoking {
                                        copy::CERTS_REVOKING
                                    } else {
                                        copy::CERTS_REVOKE
                                    },
                                    Tone::Primary,
                                    !revoking,
                                    cx.listener(|this, _, _, cx| {
                                        this.start_revoke(cx);
                                    }),
                                )
                                .flex_1(),
                            )
                            .child(
                                btn(
                                    "revoke-cancel",
                                    copy::CANCEL,
                                    Tone::Secondary,
                                    !revoking,
                                    cx.listener(|this, _, _, cx| {
                                        this.app.cancel_revoke();
                                        cx.notify();
                                    }),
                                )
                                .flex_1(),
                            ),
                    ),
            )
    }

    fn device_dropdown(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let unavailable = self.app.device_search_error.is_some()
            || self
                .app
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| !snapshot.usbmuxd_reachable);
        let searching = !self.app.device_list_loaded;
        let panel_bg = if self.app.devices.is_empty() {
            SEARCH_EMPTY_BG
        } else {
            CARD
        };
        let mut panel = div()
            .id("device-dropdown")
            .absolute()
            .top(px(CONTENT_PAD_Y
                + TOGGLE_HEIGHT
                + GAP
                + CONTROL_HEIGHT
                + GAP))
            .left(px(CONTENT_PAD_X))
            .right(px(CONTENT_PAD_X))
            .rounded(px(CONTROL_RADIUS))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(panel_bg))
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(2.));

        if !self.app.devices.is_empty() {
            for (index, device) in self.app.devices.iter().take(10).enumerate() {
                let udid = device.udid.clone();
                let selected = self.app.is_selected_device(&device.udid);
                let description =
                    format!("{}：{} · {}", device.name, device.model, device.connection);
                let row = div()
                    .id(("device-option", index))
                    .flex_none()
                    .h(px(46.))
                    .rounded(px(CONTROL_RADIUS - 2.))
                    .px(px(DEVICE_OPTION_PAD_X))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(DEVICE_OPTION_ICON_GAP))
                    .child(device_icon(device.kind_icon, DEVICE_LIST_ICON_SIZE))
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
                let row = if selected {
                    row.bg(rgb(DROP_HOVER_BG))
                } else {
                    row
                };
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
        panel = panel
            .h(px(68.))
            .px(px(SELECT_PAD_X))
            .flex_row()
            .items_center()
            .gap(px(DEVICE_OPTION_ICON_GAP));
        let indicator: AnyElement = if unavailable {
            div()
                .w(px(SPINNER_SIZE))
                .h(px(SPINNER_SIZE))
                .into_any_element()
        } else {
            preset_spinner(
                "device-search",
                DEVICE_SEARCH_LOADER_SIZE,
                DEVICE_SEARCH_LOADER_PERIOD_MS,
            )
            .into_any_element()
        };
        panel = panel.child(div().flex_none().px(px(SPINNER_PAD_X)).child(indicator));
        panel.child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.))
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(FONT_SIZE))
                        .text_color(rgb(TEXT))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(SMALL_SIZE))
                        .text_color(rgb(MUTED))
                        .child(message),
                ),
        )
    }

    fn toggle(&self, on: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.app.busy;
        let knob = div()
            .flex_none()
            .size(px(KNOB))
            .rounded_full()
            .bg(rgb(if on && !busy { CHROME } else { OFF_GRAY }));
        let label = spaced_label(
            if on { copy::ON } else { copy::OFF },
            if on && !busy { TEXT } else { OFF_GRAY },
        );
        let toggle = div()
            .id("account-toggle")
            .flex_none()
            .h(px(TOGGLE_HEIGHT))
            .rounded(px(TOGGLE_HEIGHT / 2.))
            .border(px(TOGGLE_BORDER))
            .border_color(rgb(if busy { LINE } else { PILL_BORDER }))
            .bg(rgb(if busy { BODY } else { PILL_BG }))
            .flex()
            .flex_row()
            .items_center()
            .justify_between();
        let toggle = if on {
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
        };
        if busy {
            toggle.opacity(DISABLED_OPACITY)
        } else {
            toggle.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    if on {
                        this.app.click_on();
                    } else {
                        this.app.open_connect_wizard();
                    }
                    this.sync_window_size(window, cx);
                    cx.notify();
                }),
            )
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
            let area = if let Some(error) = self.app.ipa_error.as_deref() {
                area.child(error.to_string())
            } else if let Some(path) = self.app.selected_ipa.as_ref() {
                let file_name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned();
                area.child(file_name).child(path.display().to_string())
            } else {
                copy::DROP_IPA
                    .lines()
                    .fold(area, |area, line| area.child(line))
            };
            if on && !self.app.device_dropdown_open {
                area.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.choose_ipa(cx)),
                )
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                    match paths.paths() {
                        [path] => {
                            this.select_ipa(path.clone(), cx);
                        }
                        [] => this
                            .app
                            .report_ipa_error("The dropped item had no file path".into()),
                        _ => this.app.report_ipa_error(copy::ONE_IPA_AT_A_TIME.into()),
                    }
                    cx.notify();
                }))
                .drag_over::<ExternalPaths>(|style, _, _, _| {
                    style.border_color(rgb(LINK)).bg(rgb(DROP_HOVER_BG))
                })
            } else {
                area
            }
        } else {
            area.child(copy::ACCOUNT_DISCONNECTED)
                .child(copy::CLICK_TO_CONNECT)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.app.open_connect_wizard();
                        this.sync_window_size(window, cx);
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
        let signing = self.app.signing;
        form_shell(
            "login-scroll",
            copy::CONNECT_TITLE,
            form_body()
                .child(labeled(
                    copy::APPLE_ID,
                    field_input(&self.email_input, "apple-id-email").disabled(signing),
                ))
                .child(labeled(copy::PASSWORD, self.password_field(cx)))
                .child(if connecting {
                    hint(copy::CONNECTING).into_any_element()
                } else if let Some(error) = self.app.error.clone() {
                    error_text(error).into_any_element()
                } else if signing {
                    hint(copy::SIGN_PASSWORD_HINT).into_any_element()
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
                    } else if signing {
                        copy::SUBMIT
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
        let locked = self.app.anisette_checking() || self.app.anisette_adding();
        let mut extras = div().flex().flex_col().gap(px(PRESET_GAP));
        for (index, url) in self.app.anisette_extras.iter().enumerate() {
            extras =
                extras.child(self.anisette_row(("anisette-extra", index), url, true, locked, cx));
        }
        let mut presets = div().flex().flex_col().gap(px(PRESET_GAP));
        for (index, url) in suggestions.iter().enumerate() {
            presets = presets.child(self.anisette_row(("anisette", index), url, false, locked, cx));
        }
        let url_row = div()
            .flex()
            .flex_row()
            .gap(px(GAP))
            .child(
                div()
                    .flex_1()
                    .child(field_input(&self.anisette_input, "anisette-url").disabled(locked)),
            )
            .child(
                btn(
                    "anisette-add",
                    copy::ADD,
                    Tone::Secondary,
                    !locked,
                    cx.listener(|this, _, window, cx| {
                        let url = this.anisette_input.read(cx).value().to_string();
                        this.app.anisette_draft = url;
                        this.app.add_anisette_extra();
                        let draft = this.app.anisette_draft.clone();
                        this.anisette_input.update(cx, |input, cx| {
                            input.set_value(draft, window, cx);
                        });
                        this.synced_anisette_draft = Some(this.app.anisette_draft.clone());
                        cx.notify();
                    }),
                )
                .w(px(52.)),
            );
        let mut body = form_body()
            .child(if let Some(error) = self.app.error.clone() {
                error_text(error).into_any_element()
            } else {
                hint(copy::ANISETTE_HINT).into_any_element()
            })
            .child(labeled(copy::URL, url_row));
        if !self.app.anisette_extras.is_empty() {
            body = body.child(labeled(copy::EXTRAS, extras));
        }
        body = body.child(labeled(copy::SUGGESTED, presets));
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
                anisette_continue(
                    self.app.anisette_checking(),
                    !self.app.anisette_adding(),
                    cx,
                ),
            ),
        )
    }

    fn anisette_row(
        &self,
        id: impl Into<ElementId>,
        url: &str,
        extra: bool,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut row = card(id)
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
        if extra && !locked {
            let value = url.to_string();
            row = row.child(
                div()
                    .id(SharedString::from(format!("anisette-remove-{url}")))
                    .cursor_pointer()
                    .text_color(rgb(MUTED))
                    .child(copy::REMOVE)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.app.remove_anisette_extra(&value);
                        cx.notify();
                    })),
            );
        }
        row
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
                    methods =
                        methods.child(method_card("2fa-devices", copy::SEND_TO_DEVICES).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.submit_two_factor(
                                    TwoFactorCallbackResponse::SendToDevices,
                                    cx,
                                );
                            }),
                        ));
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
    text.chars()
        .fold(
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
        None => preset_spinner(url, SMALL_SIZE, 800).into_any_element(),
    }
}

// gpui-kit's loader SVG uses a 24-unit viewBox with a 20-unit visible circle,
// so 16.8 px renders the same visible diameter as iced's 14 px canvas spinner.
// iced advances the dropdown spinner 0.12 rad per 50 ms tick (~2618 ms per turn).
const DEVICE_SEARCH_LOADER_SIZE: f32 = 16.8;
const DEVICE_SEARCH_LOADER_PERIOD_MS: u64 = 2618;

fn preset_spinner(url: &str, size: f32, period_ms: u64) -> impl IntoElement {
    svg()
        .path("icons/loader-circle.svg")
        .w(px(size))
        .h(px(size))
        .flex_none()
        .text_color(rgb(MUTED))
        .with_timed_transformation(TimedTransformation::rotation(
            Duration::from_millis(period_ms),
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

fn device_row(
    label: String,
    icon: &'static str,
    label_color: u32,
    shake_offset: f32,
) -> Stateful<Div> {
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
        .pl(px(SELECT_PAD_X + shake_offset))
        .pr(px(SELECT_PAD_X - shake_offset))
        .gap(px(SELECT_GAP))
        .child(device_icon(icon, FONT_SIZE))
        .child(
            div()
                .flex_1()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_color(rgb(label_color))
                .child(label),
        )
        .child(chevron())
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

fn anisette_continue(
    checking: bool,
    can_submit: bool,
    cx: &mut Context<CompactPage>,
) -> Stateful<Div> {
    let mut label = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(SELECT_GAP));
    if checking {
        label = label.child(spinner(WHITE));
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
    } else if can_submit {
        base.cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| {
                let url = this.anisette_input.read(cx).value().to_string();
                this.app.anisette_draft = url;
                let retry = this.app.submit_anisette();
                let draft = this.app.anisette_draft.clone();
                this.anisette_input.update(cx, |input, cx| {
                    input.set_value(draft, window, cx);
                });
                this.synced_anisette_draft = Some(this.app.anisette_draft.clone());
                if let Some(bridge) = retry {
                    this.spawn_connect(bridge, cx);
                }
                cx.notify();
            }))
    } else {
        base.opacity(DISABLED_OPACITY)
    }
}

fn sign_ipa_button(signing: bool, can_sign: bool, cx: &mut Context<CompactPage>) -> Stateful<Div> {
    if signing {
        div()
            .id("sign-ipa")
            .h(px(CONTROL_HEIGHT))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(SELECT_GAP))
            .w_full()
            .rounded(px(CONTROL_RADIUS))
            .font_weight(FontWeight(400.))
            .bg(rgb(CHROME))
            .text_color(rgb(WHITE))
            .child(spinner(WHITE))
            .child(copy::SIGNING)
    } else {
        btn(
            "sign-ipa",
            copy::SIGN,
            Tone::Primary,
            can_sign,
            cx.listener(|this, _, _, cx| this.start_sign(cx)),
        )
        .flex_none()
        .font_weight(FontWeight(400.))
        .w_full()
    }
}

fn install_ipa_button(can_install: bool, cx: &mut Context<CompactPage>) -> Stateful<Div> {
    btn(
        "install-ipa",
        copy::INSTALL,
        Tone::Primary,
        can_install,
        cx.listener(|this, _, _, cx| this.start_install(cx)),
    )
    .flex_none()
    .font_weight(FontWeight(400.))
    .w_full()
}

fn chevron() -> impl IntoElement {
    svg()
        .data(icons::CHEVRON_DOWN)
        .w(px(CHEVRON_SIZE))
        .h(px(CHEVRON_SIZE))
        .flex_none()
        .text_color(rgb(MUTED))
}

fn spinner(color: u32) -> impl IntoElement {
    svg()
        .path("icons/loader-circle.svg")
        .w(px(SPINNER_SIZE))
        .h(px(SPINNER_SIZE))
        .flex_none()
        .text_color(rgb(color))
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

struct LogPage {
    lines: Vec<logging::DisplayLine>,
    generation: u64,
    line_selection: logging::LineSelection,
    context_menu: Option<(Option<u64>, Point<Pixels>)>,
    selection: TextSelectionHandle,
    scroll: ScrollHandle,
    _keys: gpui_kit::Subscription,
}

impl LogPage {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _ = window;
        let keys = cx.observe_keystrokes(|this, event, _, cx| {
            let modifiers = event.keystroke.modifiers;
            let command = modifiers.control || modifiers.platform;
            if !command {
                return;
            }
            if event.keystroke.key.eq_ignore_ascii_case("a") {
                this.line_selection.select_all(&this.lines);
                cx.notify();
                return;
            }
            if event.keystroke.key.eq_ignore_ascii_case("c") && !this.line_selection.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(
                    this.line_selection.copy_text(&this.lines),
                ));
            }
        });
        let mut page = Self {
            lines: Vec::new(),
            generation: 0,
            line_selection: logging::LineSelection::default(),
            context_menu: None,
            selection: TextSelectionHandle::new("", cx),
            scroll: ScrollHandle::new(),
            _keys: keys,
        };
        page.sync_lines();
        page.start_poll(cx);
        page
    }

    fn start_poll(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let keep = this
                .update(cx, |this, cx| {
                    this.sync_lines();
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    fn sync_lines(&mut self) {
        let (generation, lines) = logging::snapshot();
        if generation == self.generation {
            return;
        }
        let offset = self.scroll.offset();
        let max = self.scroll.max_offset();
        let follow = logging::scrollbar_at_bottom(-f32::from(offset.y), f32::from(max.y));
        self.generation = generation;
        self.line_selection.retain(&lines);
        if let Some((Some(seq), _)) = self.context_menu {
            if logging::line_body(&lines, seq).is_none() {
                self.context_menu = None;
            }
        }
        self.lines = lines;
        if follow {
            self.scroll.scroll_to_bottom();
        }
    }

    fn open_context(&mut self, seq: Option<u64>, event: &MouseDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if let Some(seq) = seq {
            self.line_selection.click(seq);
        }
        self.context_menu = Some((seq, event.position));
        cx.notify();
    }

    fn close_context(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        cx.notify();
    }

    fn copy_context_line(&mut self, cx: &mut Context<Self>) {
        if let Some((Some(seq), _)) = self.context_menu.take() {
            if let Some(text) = logging::line_body(&self.lines, seq) {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
        }
        cx.notify();
    }

    fn clear_logs(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.line_selection = logging::LineSelection::default();
        logging::clear();
        self.sync_lines();
        cx.notify();
    }

    fn log_context_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some((seq, position)) = self.context_menu else {
            return div().into_any_element();
        };
        let mut items: Vec<AnyElement> = Vec::new();
        if seq.is_some() {
            items.push(
                self.log_context_item(cx, "log-copy", icons::COPY, copy::LOGS_COPY, |this, cx| {
                    this.copy_context_line(cx);
                })
                .into_any_element(),
            );
        }
        items.push(
            self.log_context_item(
                cx,
                "log-clear",
                icons::TRASH,
                copy::LOGS_CLEAR,
                |this, cx| {
                    this.clear_logs(cx);
                },
            )
            .into_any_element(),
        );
        div()
            .id("log-context-overlay")
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("log-context-scrim")
                    .absolute()
                    .inset_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.close_context(cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.close_context(cx);
                        }),
                    ),
            )
            .child(
                div()
                    .id("log-context-menu")
                    .absolute()
                    .left(position.x)
                    .top(position.y)
                    .w(px(120.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(CARD))
                    .text_color(rgb(TEXT))
                    .p(px(4.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(items),
            )
            .into_any_element()
    }

    fn log_context_item(
        &self,
        cx: &mut Context<Self>,
        id: &'static str,
        icon: &'static [u8],
        label: &'static str,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .h(px(28.))
            .px(px(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(DROP_HOVER_BG)))
            .child(
                svg()
                    .data(icon)
                    .w(px(12.))
                    .h(px(12.))
                    .text_color(rgb(MUTED)),
            )
            .child(
                div()
                    .text_size(px(SMALL_SIZE))
                    .text_color(rgb(TEXT))
                    .child(label),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                on_click(this, cx);
            }))
    }

    fn log_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let body = div()
            .id("log-body")
            .flex_1()
            .w_full()
            .text_size(px(SMALL_SIZE))
            .font_family(crate::common::log_font::FAMILY)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.open_context(None, event, cx);
                }),
            );
        if self.lines.is_empty() {
            return body
                .p(px(8.))
                .text_color(rgb(MUTED))
                .child(copy::LOGS_EMPTY);
        }
        let digits = logging::gutter_digits(self.lines.last().map(|line| line.seq).unwrap_or(0));
        let gutter_width = log_gutter_width(digits);
        let line_selection = self.line_selection;
        let selection = self.selection.clone();
        body.flex()
            .flex_col()
            .min_w(px(0.))
            .overflow_x_hidden()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(self.lines.iter().map(|line| {
                let seq = line.seq;
                let selected = line_selection.contains(&self.lines, seq);
                let text = line.body();
                let highlights = log_level_highlights(&text);
                let seq_color = if selected { TEXT } else { MUTED };
                let level_color = match line.level {
                    log::Level::Error => DANGER,
                    _ => TEXT,
                };
                div()
                    .id(("log-row", seq))
                    .w_full()
                    .min_w(px(0.))
                    .flex()
                    .flex_row()
                    .items_stretch()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.open_context(Some(seq), event, cx);
                        }),
                    )
                    .child(
                        div()
                            .id(("log-gutter", seq))
                            .w(px(gutter_width))
                            .flex_none()
                            .px(px(6.))
                            .py(px(1.))
                            .flex()
                            .justify_end()
                            .items_start()
                            .bg(rgb(if selected {
                                LOG_GUTTER_SELECTED_BG
                            } else {
                                LOG_GUTTER_BG
                            }))
                            .border_r(px(1.))
                            .border_color(rgb(LINE))
                            .text_color(rgb(seq_color))
                            .child(seq.to_string())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    if event.modifiers.shift {
                                        this.line_selection.shift_click(seq);
                                    } else {
                                        this.line_selection.click(seq);
                                    }
                                    cx.notify();
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    this.open_context(Some(seq), event, cx);
                                }),
                            ),
                    )
                    .child({
                        let text_row = div()
                            .id(("log-text-row", seq))
                            .flex_1()
                            .min_w(px(0.))
                            .w_full()
                            .px(px(8.))
                            .py(px(1.));
                        let text_row = if crate::chrome::is_resizing() {
                            text_row.whitespace_nowrap()
                        } else {
                            text_row.whitespace_normal()
                        };
                        text_row
                            .bg(rgb(if selected { DROP_HOVER_BG } else { BODY }))
                            .text_color(rgb(level_color))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    this.open_context(Some(seq), event, cx);
                                }),
                            )
                            .child(
                                SelectableText::with_handle(
                                    ("log-text", seq),
                                    selection.clone(),
                                    text,
                                )
                                .document_order(seq)
                                .highlights(highlights),
                            )
                    })
            }))
    }
}

impl Render for LogPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BODY))
            .text_color(rgb(TEXT))
            .rounded(px(WINDOW_RADIUS))
            .border_x(px(WINDOW_BORDER_WIDTH))
            .border_b(px(WINDOW_BORDER_WIDTH))
            .border_t(px(WINDOW_BORDER_TOP_WIDTH))
            .border_color(rgb(LOG_FRAME))
            .overflow_hidden()
            .child(
                div()
                    .h(px(BAR_HEIGHT))
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .bg(rgb(LOG_FRAME))
                    .text_color(rgb(WHITE))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, window, _| {
                            window.start_window_move();
                        }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_center()
                            .text_size(px(BAR_TITLE_SIZE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(copy::LOGS_TITLE),
                    )
                    .child(
                        div()
                            .id("log-close")
                            .w(px(BAR_BUTTON_WIDTH))
                            .h(px(BAR_HEIGHT))
                            .flex()
                            .flex_row()
                            .justify_end()
                            .items_center()
                            .child(
                                svg()
                                    .data(icons::X)
                                    .w(px(BAR_ICON_SIZE))
                                    .h(px(BAR_ICON_SIZE))
                                    .text_color(rgb(WHITE)),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|_, _, window, cx| {
                                    cx.stop_propagation();
                                    window.remove_window();
                                }),
                            ),
                    ),
            )
            .child(self.log_body(cx))
            .child(self.log_context_overlay(cx))
            .child(log_resize_hit(
                "log-resize-n",
                crate::chrome::ResizeEdge::North,
                CursorStyle::ResizeUpDown,
                cx,
                |div| {
                    div.top_0()
                        .left_0()
                        .right_0()
                        .h(px(WINDOW_BORDER_TOP_WIDTH))
                },
            ))
            .child(log_resize_hit(
                "log-resize-s",
                crate::chrome::ResizeEdge::South,
                CursorStyle::ResizeUpDown,
                cx,
                |div| div.bottom_0().left_0().right_0().h(px(WINDOW_BORDER_WIDTH)),
            ))
            .child(log_resize_hit(
                "log-resize-w",
                crate::chrome::ResizeEdge::West,
                CursorStyle::ResizeLeftRight,
                cx,
                |div| div.top_0().bottom_0().left_0().w(px(WINDOW_BORDER_WIDTH)),
            ))
            .child(log_resize_hit(
                "log-resize-e",
                crate::chrome::ResizeEdge::East,
                CursorStyle::ResizeLeftRight,
                cx,
                |div| div.top_0().bottom_0().right_0().w(px(WINDOW_BORDER_WIDTH)),
            ))
            .child(log_resize_hit(
                "log-resize-nw",
                crate::chrome::ResizeEdge::NorthWest,
                CursorStyle::ResizeUpLeftDownRight,
                cx,
                |div| {
                    div.top_0()
                        .left_0()
                        .w(px(WINDOW_BORDER_WIDTH))
                        .h(px(WINDOW_BORDER_WIDTH))
                },
            ))
            .child(log_resize_hit(
                "log-resize-ne",
                crate::chrome::ResizeEdge::NorthEast,
                CursorStyle::ResizeUpRightDownLeft,
                cx,
                |div| {
                    div.top_0()
                        .right_0()
                        .w(px(WINDOW_BORDER_WIDTH))
                        .h(px(WINDOW_BORDER_WIDTH))
                },
            ))
            .child(log_resize_hit(
                "log-resize-sw",
                crate::chrome::ResizeEdge::SouthWest,
                CursorStyle::ResizeUpRightDownLeft,
                cx,
                |div| {
                    div.bottom_0()
                        .left_0()
                        .w(px(WINDOW_BORDER_WIDTH))
                        .h(px(WINDOW_BORDER_WIDTH))
                },
            ))
            .child(log_resize_hit(
                "log-resize-se",
                crate::chrome::ResizeEdge::SouthEast,
                CursorStyle::ResizeUpLeftDownRight,
                cx,
                |div| {
                    div.bottom_0()
                        .right_0()
                        .w(px(WINDOW_BORDER_WIDTH))
                        .h(px(WINDOW_BORDER_WIDTH))
                },
            ))
    }
}

fn log_resize_hit(
    id: &'static str,
    edge: crate::chrome::ResizeEdge,
    cursor: CursorStyle,
    cx: &mut Context<LogPage>,
    style: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> impl IntoElement {
    style(div().id(id).absolute()).cursor(cursor).on_mouse_down(
        MouseButton::Left,
        cx.listener(move |_, _, window, cx| {
            cx.stop_propagation();
            crate::chrome::start_resize(window, edge);
            cx.notify();
        }),
    )
}

fn log_level_highlights(body: &str) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    logging::level_span(body)
        .map(|(range, level)| {
            let color = match level {
                log::Level::Error => rgb(DANGER),
                _ => rgb(MUTED),
            };
            vec![(
                range,
                HighlightStyle {
                    color: Some(color.into()),
                    ..Default::default()
                },
            )]
        })
        .unwrap_or_default()
}
