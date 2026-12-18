//! UI toolkit providers. One of these is compiled per build.

#[cfg(feature = "gpui")]
pub mod gpui;
#[cfg(feature = "iced")]
pub mod iced;
