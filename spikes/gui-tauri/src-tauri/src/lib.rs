//! Minimal Tauri 2 spike: open a window, press a button, run an async delay.
//!
//! Auto-verify (no manual click):
//!   SPIKE_AUTO_QUIT=1 npm run tauri -- dev
//! Exits 0 after the async task finishes (~1s).

use std::time::Instant;
use tauri::AppHandle;

#[tauri::command]
async fn run_async_task() -> Result<u128, String> {
    let started = Instant::now();
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    let elapsed_ms = started.elapsed().as_millis();
    eprintln!("SPIKE_OK tauri async_done_ms={elapsed_ms}");
    Ok(elapsed_ms)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let auto_quit = std::env::var("SPIKE_AUTO_QUIT").ok().as_deref() == Some("1");

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![run_async_task])
        .setup(move |app| {
            if auto_quit {
                let handle: AppHandle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    match run_async_task().await {
                        Ok(_ms) => {
                            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                            handle.exit(0);
                        }
                        Err(err) => {
                            eprintln!("SPIKE_FAIL tauri {err}");
                            handle.exit(1);
                        }
                    }
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
