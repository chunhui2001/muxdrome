use std::path::PathBuf;

use muxdrome_core::IpaInspection;

pub async fn inspect_ipa_on_worker(path: PathBuf) -> Result<IpaInspection, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("muxdrome-ipa-inspection".into())
        .spawn(move || {
            let result = muxdrome_core::inspect_ipa(&path).map_err(|error| error.to_string());
            let _ = tx.send(result);
        })
        .map_err(|error| format!("IPA inspection worker failed: {error}"))?;
    rx.await
        .unwrap_or_else(|_| Err("IPA inspection worker dropped".into()))
}

pub fn format_file_size(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = KIB * 1024;

    if bytes >= MIB {
        format!("{:.1} MB", bytes as f64 / MIB as f64)
    } else if bytes >= KIB {
        format!("{:.0} KB", bytes as f64 / KIB as f64)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_size_uses_readable_binary_units() {
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(1536), "2 KB");
        assert_eq!(format_file_size(25 * 1024 * 1024), "25.0 MB");
    }
}
