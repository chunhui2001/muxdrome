//! CLI entry. See docs/07-phase1-plan.md.

mod interact;
mod logging;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use clap::{Parser, Subcommand};
use interact::Terminal;
use muxdrome_core::Interact;

#[derive(Parser, Debug)]
#[command(
    name = "muxdrome",
    about = "Sign and install IPAs with an Apple ID (Sideloadly-class tool)",
    long_about = None
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// List devices connected through usbmuxd
    Devices,
    /// Sign in with an Apple ID (2FA in the terminal; no sign or install)
    Login,
    /// Log out a chosen account (keychain password / cert; optional shared Anisette)
    Logout,
    /// Resign an IPA into $MUXDROME_HOME/work (no device)
    Sign {
        /// Path to .ipa
        ipa: PathBuf,
    },
    /// List development certificates for the logged-in Apple ID (no device)
    Certs,
    /// Sign an IPA, then install over USB (exactly one USB device at install time)
    Install {
        /// Path to .ipa
        ipa: PathBuf,
    },
    /// Report init status, library versions, and local config
    Doctor,
}

#[tokio::main]
async fn main() -> Result<()> {
    logging::init();
    // Before clap, so a bad init fails every command the same way.
    muxdrome_core::init_runtime()?;

    let io: Arc<dyn Interact> = Arc::new(Terminal);
    let cli = Cli::parse();
    match cli.command {
        Commands::Doctor => muxdrome_core::doctor().await,
        Commands::Devices => muxdrome_core::devices().await,
        Commands::Login => muxdrome_core::login(io).await,
        Commands::Logout => muxdrome_core::logout(io),
        Commands::Sign { ipa } => muxdrome_core::sign(ipa, io).await,
        Commands::Certs => muxdrome_core::certs(io).await,
        Commands::Install { ipa } => muxdrome_core::install(ipa, io).await.map(|_| ()),
    }
}
