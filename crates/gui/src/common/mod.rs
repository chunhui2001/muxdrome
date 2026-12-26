//! Toolkit-agnostic GUI logic shared by every provider.
//!
//! Providers (`provider/gpui`, `provider/iced`) depend on this module. This
//! module does not import gpui-kit, iced, or any other UI toolkit, so a
//! provider upgrade stays local.

pub mod account;
pub mod anisette;
pub mod app;
pub mod copy;
pub mod icons;
pub mod install;
pub mod interact;
pub mod ipa;
pub mod log_font;
pub mod logging;
pub mod signing;
pub mod status;
pub mod style;

pub use app::HOME_HEIGHT;
