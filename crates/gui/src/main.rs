//! muxdrome GUI entry. Read-only doctor status.
//!
//! Select the shell at build time:
//!   cargo build -p muxdrome-gui --no-default-features --features gpui
//!   cargo build -p muxdrome-gui --no-default-features --features iced
//! `make build-gui GUI=gpui|iced` wraps those flags. Default is gpui (gpui-kit).

mod logging;
mod status;

#[cfg(all(feature = "gpui", feature = "iced"))]
compile_error!("enable only one GUI shell: gpui or iced");

#[cfg(not(any(feature = "gpui", feature = "iced")))]
compile_error!("enable one GUI shell: gpui or iced");

#[cfg(feature = "gpui")]
mod shell_gpui;
#[cfg(feature = "iced")]
mod shell_iced;

use anyhow::Result;

fn main() -> Result<()> {
    logging::init();
    muxdrome_core::init_runtime()?;
    run_shell()
}

#[cfg(all(feature = "gpui", not(feature = "iced")))]
fn run_shell() -> Result<()> {
    shell_gpui::run()
}

#[cfg(all(feature = "iced", not(feature = "gpui")))]
fn run_shell() -> Result<()> {
    shell_iced::run()
}

#[cfg(any(
    all(feature = "gpui", feature = "iced"),
    not(any(feature = "gpui", feature = "iced"))
))]
fn run_shell() -> Result<()> {
    unreachable!("GUI shell features are checked at compile time")
}
