//! Scaffold only — install/sign logic lands in later phases.
//! See docs/05-roadmap.md.

mod logging;

use anyhow::{bail, Result};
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
    /// Log project status / doc pointers
    Doctor,
}

#[tokio::main]
async fn main() -> Result<()> {
    logging::init();
    let cli = Cli::parse();
    match cli.command {
        Commands::Doctor => {
            log::info!("muxdrome scaffold OK");
            log::info!("docs: ./docs/");
            log::info!("next: Phase 1 — wire isideload + idevice (see docs/05-roadmap.md)");
            Ok(())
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
