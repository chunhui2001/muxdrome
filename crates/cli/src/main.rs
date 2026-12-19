//! CLI entry. See docs/07-phase1-plan.md and docs/08-phase2-plan.md.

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
    name = "muxdrome-cli",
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
    /// List devices registered on the Apple developer team (Apple portal)
    TeamDevices,
    /// Connect an Apple ID account (2FA in the terminal; no sign or install)
    Connect,
    /// Disconnect a chosen Apple ID account (keychain password / cert; optional shared Anisette)
    Quit,
    /// Resign an IPA into $MUXDROME_HOME/work as .app and -signed.ipa (no device)
    Sign {
        /// Path to .ipa
        ipa: PathBuf,
        /// Override CFBundleIdentifier before the team suffix is appended
        #[arg(long = "bundle-id", value_name = "ID")]
        bundle_id: Option<String>,
        /// Override the home-screen display name
        #[arg(long, value_name = "NAME")]
        name: Option<String>,
        /// Register this device UDID on the developer team before signing
        #[arg(long, value_name = "UDID")]
        udid: Option<String>,
    },
    /// List development certificates for the connected Apple ID account (no device)
    Certs {
        /// Select development certificates by number and revoke them after confirmation
        #[arg(long)]
        revoke: bool,
    },
    /// Install an already-signed .ipa or .app over USB or Wi-Fi (does not log in to Apple ID)
    Install {
        /// Path to a signed .ipa file or .app directory
        package: PathBuf,
        /// Install to this device (USB or network) when several are visible
        #[arg(long, value_name = "UDID")]
        udid: Option<String>,
    },
    /// List user apps on a device (--list), or re-sign and reinstall one by its BUNDLE ID
    Refresh {
        /// List user apps installed on the device
        #[arg(long, conflicts_with_all = ["bundle_id", "ipa"])]
        list: bool,
        /// Installed app BUNDLE ID from `muxdrome refresh --list`
        #[arg(required_unless_present = "list")]
        bundle_id: Option<String>,
        /// Source .ipa to re-sign (required unless --list is passed)
        #[arg(long, value_name = "PATH", required_unless_present = "list")]
        ipa: Option<PathBuf>,
        /// Target this device (USB or network) when several are visible
        #[arg(long, value_name = "UDID")]
        udid: Option<String>,
    },
    /// Report init status, library versions, and local config
    Doctor,
}

#[tokio::main]
async fn main() {
    logging::init();
    if let Err(err) = run().await {
        if muxdrome_core::already_warned(&err) {
            // Known warning: already printed with file/line; make should not fail.
            return;
        }
        eprintln!("Error: {err:#}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    // Before clap, so a bad init fails every command the same way.
    muxdrome_core::init_runtime()?;

    let io: Arc<dyn Interact> = Arc::new(Terminal);
    let cli = Cli::parse();
    match cli.command {
        Commands::Doctor => muxdrome_core::doctor().await,
        Commands::Devices => muxdrome_core::devices().await,
        Commands::TeamDevices => muxdrome_core::team_devices(io).await,
        Commands::Connect => muxdrome_core::connect(io).await,
        Commands::Quit => muxdrome_core::quit(io),
        Commands::Sign {
            ipa,
            bundle_id,
            name,
            udid,
        } => {
            muxdrome_core::sign(
                ipa,
                muxdrome_core::AppOverrides { bundle_id, name },
                udid,
                io,
                log_progress(),
            )
            .await
        }
        Commands::Certs { revoke } => {
            if revoke {
                muxdrome_core::revoke_certs(io).await
            } else {
                muxdrome_core::certs(io).await
            }
        }
        Commands::Install { package, udid } => {
            muxdrome_core::install(package, udid, log_progress()).await
        }
        Commands::Refresh {
            list,
            bundle_id,
            ipa,
            udid,
        } => {
            let target = if list { None } else { bundle_id };
            muxdrome_core::refresh(target, ipa, udid, io, log_progress()).await
        }
    }
}

/// One `info` line per progress event; works the same when output is redirected.
fn log_progress() -> muxdrome_core::ProgressCallback {
    Arc::new(|event| log::info!("{event}"))
}
