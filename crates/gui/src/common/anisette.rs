//! Background probes for the Suggested Anisette URLs on the compact window.

use std::sync::mpsc::{self, Receiver};
use std::thread;

/// Probe every URL in parallel. Each finished URL is sent as `(id, url, ok)`.
pub fn spawn_suggested_probes(id: u64, urls: Vec<String>) -> Receiver<(u64, String, bool)> {
    let (tx, rx) = mpsc::channel();
    for url in urls {
        let tx = tx.clone();
        let spawned = thread::Builder::new()
            .name("muxdrome-anisette-probe".into())
            .spawn(move || {
                let ok = probe_one(&url);
                let _ = tx.send((id, url, ok));
            });
        if spawned.is_err() {
            log::error!("anisette probe worker failed to start");
        }
    }
    rx
}

fn probe_one(url: &str) -> bool {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    match runtime {
        Ok(runtime) => runtime
            .block_on(muxdrome_core::probe_anisette_url(url))
            .is_ok(),
        Err(err) => {
            log::error!("anisette probe runtime failed: {err}");
            false
        }
    }
}
