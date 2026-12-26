//! Design tokens from `docs/assets/gui-ux/mockups.html`. Values are CSS px.

pub const CHROME: u32 = 0x2c2c2e;
pub const BODY: u32 = 0xececee;
pub const LINE: u32 = 0xd2d2d6;
pub const TEXT: u32 = 0x1d1d1f;
pub const MUTED: u32 = 0x6e6e73;
pub const OFF_GRAY: u32 = 0x8e8e93;
pub const CARD: u32 = 0xffffff;
pub const WHITE: u32 = 0xffffff;
pub const PILL_BG: u32 = 0xf4f4f6;
pub const PILL_BORDER: u32 = 0xbdbdc2;
pub const DROP_BORDER: u32 = 0xb0b0b6;
pub const FOOTER_BG: u32 = 0xe6e6e9;
pub const FOOTER_LINE: u32 = 0xdddddd;
pub const DANGER: u32 = 0xb42318;
pub const LINK: u32 = 0x0a60d0;
pub const SUCCESS: u32 = 0x248a3d;

pub const FONT_SIZE: f32 = 13.0;
pub const LINE_HEIGHT: f32 = 1.35;

/// Window corner radius. The mockup uses 10; macOS system windows are larger.
pub const WINDOW_RADIUS: f32 = 6.0;
/// Width of the soft-black frame around the whole window.
pub const WINDOW_BORDER_WIDTH: f32 = 5.0;
/// Top edge of the frame is narrower than the other sides.
pub const WINDOW_BORDER_TOP_WIDTH: f32 = 3.0;
/// Soft charcoal for the window frame and title bar.
pub const SOFT_BLACK: u32 = 0x3a3a3c;
/// Logs window outer frame: lighter than [`SOFT_BLACK`] so it is not the main tool.
pub const LOG_FRAME: u32 = 0x5c5c60;
/// Logs gutter behind the line numbers (slightly darker than [`BODY`]).
pub const LOG_GUTTER_BG: u32 = 0xe4e4e7;
/// Selected gutter: darker gray, not the log-body [`DROP_HOVER_BG`].
pub const LOG_GUTTER_SELECTED_BG: u32 = 0xd5d5da;

pub const BAR_HEIGHT: f32 = 28.0;
pub const BAR_LEFT_PAD: f32 = 2.0;
pub const BAR_BUTTON_WIDTH: f32 = 22.0;
pub const BAR_ICON_SIZE: f32 = 18.0;
pub const BAR_TITLE_SIZE: f32 = 12.0;
/// Soft charcoal for the open hamburger button and its dropdown border.
pub const MENU_BORDER: u32 = 0x78787a;
/// Hover fill on hamburger menu rows (slightly lighter than SOFT_BLACK).
pub const MENU_HOVER_BG: u32 = 0x4e4e50;
/// Width of that charcoal border (px).
pub const MENU_BORDER_WIDTH: f32 = 1.0;
/// Square size of the hamburger control (inset in the 28px title bar).
pub const MENU_BUTTON_SIZE: f32 = 24.0;
/// Dropdown overlaps the title-bar bottom edge by this many px so the
/// hamburger's black fill covers the panel's top border.
pub const MENU_OVERLAP_Y: f32 = 4.0;
/// Extra leftward shift of the hamburger tab and dropdown together.
pub const MENU_SHIFT_X: f32 = 2.0;
/// Left edge of the hamburger and dropdown (may overlap the window frame).
pub const MENU_LEFT: f32 = BAR_LEFT_PAD - MENU_SHIFT_X;
/// Extra downward shift of the hamburger tab and dropdown together.
pub const MENU_SHIFT_Y: f32 = 2.0;
/// Top inset of the 24px hamburger in the 28px title bar.
pub const MENU_BUTTON_TOP: f32 = (BAR_HEIGHT - MENU_BUTTON_SIZE) / 2.0 + MENU_SHIFT_Y;
/// Dropdown top (hamburger stays at MENU_BUTTON_TOP; panel is 2px higher).
pub const MENU_DROPDOWN_TOP: f32 = BAR_HEIGHT - MENU_OVERLAP_Y;
/// Black cap on the hamburger's right edge so it meets the menu top border.
pub const MENU_RIGHT_CAP: f32 =
    MENU_BUTTON_TOP + MENU_BUTTON_SIZE - MENU_DROPDOWN_TOP - MENU_BORDER_WIDTH;
/// Sharp corners so the overlap actually covers the title-bar seam.
pub const MENU_RADIUS: f32 = 0.0;
/// Shift the hamburger glyph toward the top border (px).
pub const MENU_ICON_NUDGE_Y: f32 = 2.0;
/// Top inset of the 18px glyph in the cell under the top strip.
pub const MENU_ICON_PAD_TOP: f32 =
    (MENU_BUTTON_SIZE - MENU_BORDER_WIDTH - BAR_ICON_SIZE) / 2.0 - MENU_ICON_NUDGE_Y;

pub const CONTENT_PAD_X: f32 = 12.0;
pub const CONTENT_PAD_Y: f32 = 8.0;
pub const GAP: f32 = 8.0;
pub const FIELD_LABEL_GAP: f32 = 2.0;
pub const FIELD_LABEL_PAD_X: f32 = 2.0;
pub const FIELD_LABEL_LINE_HEIGHT: f32 = 1.15;

pub const TOGGLE_HEIGHT: f32 = 42.0;
pub const TOGGLE_BORDER: f32 = 1.5;
pub const TOGGLE_PAD_NEAR: f32 = 4.0;
pub const TOGGLE_PAD_FAR: f32 = 16.0;
pub const TOGGLE_LABEL_SIZE: f32 = 22.0;
pub const TOGGLE_LETTER_SPACING: f32 = 1.0;
pub const KNOB: f32 = 34.0;

pub const CONTROL_HEIGHT: f32 = 32.0;
pub const CONTROL_RADIUS: f32 = 8.0;
pub const SELECT_PAD_X: f32 = 8.0;
pub const SELECT_GAP: f32 = 6.0;
pub const DEVICE_OPTION_PAD_X: f32 = 4.0;
pub const DEVICE_OPTION_ICON_GAP: f32 = 4.0;
pub const FIELD_PAD_X: f32 = 10.0;

pub const DROP_BORDER_WIDTH: f32 = 1.5;
pub const DROP_RADIUS: f32 = 10.0;
pub const DROP_PAD: f32 = 8.0;
pub const DROP_HOVER_BG: u32 = 0xeaf2ff;
pub const SEARCH_EMPTY_BG: u32 = 0xf2f8e0;
pub const IPA_CARD_PADDING: f32 = 10.0;
pub const CARD_BORDER_WIDTH: f32 = 1.0;

pub const FOOTER_HEIGHT: f32 = 26.0;
pub const FOOTER_PAD_X: f32 = 10.0;
pub const FOOTER_GAP: f32 = 6.0;
pub const SMALL_SIZE: f32 = 11.0;

/// Pixel width of the Logs gutter for `digits` (at least 4).
pub fn log_gutter_width(digits: usize) -> f32 {
    SMALL_SIZE * 0.7 * digits as f32 + 16.0
}

pub const TITLE_SIZE: f32 = 15.0;
pub const ERROR_SIZE: f32 = 12.0;
pub const LINK_SIZE: f32 = 12.0;
pub const BACK_BUTTON_WIDTH: f32 = 72.0;
pub const ROW_BUTTON_GAP: f32 = 6.0;
pub const ROW_BUTTON_SIZE: f32 = 12.0;
pub const PRESET_GAP: f32 = 4.0;
pub const PRESET_PAD_X: f32 = 8.0;
pub const PRESET_PAD_Y: f32 = 5.0;
pub const PRESET_LINE_HEIGHT: f32 = 1.25;
pub const METHOD_PAD_Y: f32 = 6.0;
pub const DISABLED_OPACITY: f32 = 0.45;
pub const SPINNER_SIZE: f32 = 14.0;
pub const SPINNER_PAD_X: f32 = 8.0;
pub const EYE_ICON_SIZE: f32 = 14.0;
pub const CHEVRON_SIZE: f32 = 12.0;
pub const PASSWORD_TOGGLE_WIDTH: f32 = 22.0;
pub const DEVICE_LIST_ICON_SIZE: f32 = 16.0;

pub const SHEET_PAD_X: f32 = 10.0;
pub const SHEET_PAD_TOP: f32 = 8.0;
pub const SHEET_PAD_BOTTOM: f32 = 12.0;
pub const SHEET_GAP: f32 = 10.0;

pub const LOG_WINDOW_WIDTH: f32 = 520.0;
pub const LOG_WINDOW_HEIGHT: f32 = 360.0;
pub const LOG_WINDOW_MIN_WIDTH: f32 = 360.0;
pub const LOG_WINDOW_MIN_HEIGHT: f32 = 200.0;
