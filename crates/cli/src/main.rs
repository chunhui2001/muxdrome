//! CLI entry. Sign and install land in later Phase 1 iterations.
//! See docs/07-phase1-plan.md.

mod config;
mod logging;

use anyhow::{anyhow, bail, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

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
    /// List connected iOS devices (not implemented yet)
    Devices,
    /// Sign and install an IPA (not implemented yet)
    Install {
        /// Path to .ipa
        ipa: PathBuf,
        /// Device UDID (optional; default = first connected)
        #[arg(long)]
        udid: Option<String>,
    },
    /// Report init status, library versions, and local config
    Doctor,
}

#[tokio::main]
async fn main() -> Result<()> {
    logging::init();
    // Before clap, so a bad init fails every command the same way.
    init_isideload()?;
    // Names the pinned usbmuxd API. No device connection in this iteration.
    let _ = std::any::type_name::<idevice::usbmuxd::UsbmuxdConnection>();

    let cli = Cli::parse();
    match cli.command {
        Commands::Doctor => {
            log::info!("isideload init ok");
            log::info!("isideload version {}", env!("MUXDROME_ISIDELOAD_VERSION"));
            log::info!("idevice version {}", env!("MUXDROME_IDEVICE_VERSION"));
            config::doctor_report()
        }
        Commands::Devices => {
            bail!("not implemented yet — see docs/05-roadmap.md Phase 1")
        }
        Commands::Install { ipa, udid } => {
            let _ = udid;
            if !ipa.exists() {
                bail!("IPA not found: {}", ipa.display());
            }
            bail!(
                "install not implemented yet for {} — see docs/05-roadmap.md Phase 1",
                ipa.display()
            )
        }
    }
}

fn init_isideload() -> Result<()> {
    isideload::init().map_err(|err| anyhow!("isideload init failed: {err}"))
}
