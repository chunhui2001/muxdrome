use std::path::{Path, PathBuf};

use muxdrome_core::IpaInspection;

pub fn truncate_path_head(path: &Path, max_width: f32, font_size: f32) -> String {
    // Reserve a safety margin so the rendered text never touches the container edge.
    let safe_max_width = max_width * 0.9;
    let path = path.to_string_lossy();
    let estimated_char_width = |character: char| {
        if !character.is_ascii() {
            font_size
        } else if character.is_ascii_whitespace() {
            font_size * 0.3
        } else if character.is_ascii_punctuation() {
            font_size * 0.4
        } else if character.is_ascii_uppercase() {
            font_size * 0.65
        } else if character.is_ascii_digit() {
            font_size * 0.55
        } else if matches!(character, 'i' | 'j' | 'l' | 'r' | 't' | 'f') {
            font_size * 0.35
        } else if matches!(character, 'm' | 'w') {
            font_size * 0.8
        } else {
            font_size * 0.5
        }
    };
    if path.chars().map(estimated_char_width).sum::<f32>() <= safe_max_width {
        return path.into_owned();
    }

    let mut suffix = Vec::new();
    let mut width = font_size;
    for character in path.chars().rev() {
        let character_width = estimated_char_width(character);
        if width + character_width > safe_max_width {
            break;
        }
        suffix.push(character);
        width += character_width;
    }

    let mut truncated = String::from("…");
    truncated.extend(suffix.into_iter().rev());
    truncated
}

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

    #[test]
    fn long_preview_paths_keep_the_tail() {
        let path = Path::new("/Users/example/very/long/workspace/output/app.ipa");
        let truncated = truncate_path_head(path, 90.0, 11.0);

        assert!(truncated.starts_with('…'));
        assert!(truncated.ends_with("app.ipa"));
        assert!(truncated.len() < path.to_string_lossy().len());
    }

    #[test]
    fn short_preview_paths_are_unchanged() {
        let path = Path::new("/tmp/app.ipa");
        assert_eq!(
            truncate_path_head(path, 200.0, 11.0),
            path.display().to_string()
        );
    }
}
