//! Install worker for the GUI: runs `muxdrome_core::install` on a background
//! thread and forwards progress events through a channel.

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use muxdrome_core::{InstallStage, Progress, ProgressCallback};

/// Install progress events forwarded to the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InstallProgress {
    Stage(InstallStage),
    Percent(u8),
}

pub async fn install_ipa_on_worker(
    path: PathBuf,
    udid: Option<String>,
    progress_tx: Sender<InstallProgress>,
) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("muxdrome-install".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let result = match runtime {
                Ok(runtime) => runtime.block_on(async move {
                    let progress: ProgressCallback = Arc::new(move |event| {
                        match *event {
                            Progress::InstallStage(stage) => {
                                let _ = progress_tx.send(InstallProgress::Stage(stage));
                            }
                            Progress::InstallPercent(percent) => {
                                let _ = progress_tx.send(InstallProgress::Percent(percent));
                            }
                            _ => {}
                        }
                    });
                    muxdrome_core::install(path, udid, progress)
                        .await
                        .map_err(|error| {
                            let message = error.to_string();
                            muxdrome_core::classify_install_like(&message).unwrap_or(message)
                        })
                }),
                Err(error) => Err(format!("install runtime failed: {error}")),
            };
            let _ = tx.send(result);
        })
        .map_err(|error| format!("install worker failed: {error}"))?;
    rx.await
        .unwrap_or_else(|_| Err("install worker dropped".into()))
}
