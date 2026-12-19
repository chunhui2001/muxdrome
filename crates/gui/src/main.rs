//! muxdrome GUI entry. Compact window plus Apple ID connect / quit.
//!
//! Layout:
//!   `common/` — toolkit-agnostic compact-window state, account, and Interact
//!   `provider/gpui/` — gpui-kit window and widgets
//!   `provider/iced/` — iced window and widgets
//!
//! Select the provider at build time:
//!   cargo build -p muxdrome-gui --no-default-features --features gpui
//!   cargo build -p muxdrome-gui --no-default-features --features iced
//! `make build-gui GUI_PROVIDER=gpui|iced` wraps those flags. Default is gpui (gpui-kit).

mod chrome;
mod common;
mod provider;

#[cfg(all(feature = "gpui", feature = "iced"))]
compile_error!("enable only one GUI provider: gpui or iced");

#[cfg(not(any(feature = "gpui", feature = "iced")))]
compile_error!("enable one GUI provider: gpui or iced");

use anyhow::Result;

fn main() -> Result<()> {
    common::logging::init();
    muxdrome_core::init_runtime()?;
    run_provider()
}

#[cfg(all(feature = "gpui", not(feature = "iced")))]
fn run_provider() -> Result<()> {
    provider::gpui::run()
}

#[cfg(all(feature = "iced", not(feature = "gpui")))]
fn run_provider() -> Result<()> {
    provider::iced::run()
}

#[cfg(any(
    all(feature = "gpui", feature = "iced"),
    not(any(feature = "gpui", feature = "iced"))
))]
fn run_provider() -> Result<()> {
    unreachable!("GUI provider features are checked at compile time")
}
