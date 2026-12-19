use std::path::PathBuf;
use std::sync::{mpsc::Sender, Arc};

use muxdrome_core::{AppOverrides, Interact, Progress, ProgressCallback, SignStage};

use super::interact::GuiBridge;
use super::style::{LINE_HEIGHT, SMALL_SIZE};

pub fn sign_error_height(error: &str, content_width: f32) -> f32 {
    let max_width = (content_width / SMALL_SIZE).max(1.0);
    let lines = error
        .split('\n')
        .map(|paragraph| wrapped_line_count(paragraph, max_width))
        .sum::<usize>()
        .max(1);
    lines as f32 * SMALL_SIZE * LINE_HEIGHT
}

fn wrapped_line_count(paragraph: &str, max_width: f32) -> usize {
    let mut lines = 1;
    let mut width = 0.0;
    let mut has_content = false;

    for word in paragraph.split_whitespace() {
        let word_width = word.chars().map(character_width).sum::<f32>();
        let space_width = if has_content {
            character_width(' ')
        } else {
            0.0
        };
        if has_content && width + space_width + word_width > max_width {
            lines += 1;
            width = 0.0;
            has_content = false;
        } else if has_content {
            width += space_width;
        }

        for character in word.chars() {
            let next_width = character_width(character);
            if has_content && width + next_width > max_width {
                lines += 1;
                width = 0.0;
            }
            width += next_width;
            has_content = true;
        }
    }

    lines
}

fn character_width(character: char) -> f32 {
    match character {
        '\t' => 2.2,
        character if character.is_ascii_whitespace() => 0.28,
        'i' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' => 0.3,
        'M' | 'W' | '@' | '%' | '&' | 'Q' => 0.85,
        character if character.is_ascii_uppercase() => 0.64,
        character if character.is_ascii() => 0.52,
        _ => 1.0,
    }
}

pub async fn sign_ipa_on_worker(
    path: PathBuf,
    udid: Option<String>,
    bridge: GuiBridge,
    progress_tx: Sender<SignStage>,
) -> Result<PathBuf, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("muxdrome-sign".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let result = match runtime {
                Ok(runtime) => runtime.block_on(async move {
                    let io: Arc<dyn Interact> = Arc::new(bridge);
                    let progress: ProgressCallback = Arc::new(move |event| {
                        if let Progress::Sign(stage) = *event {
                            let _ = progress_tx.send(stage);
                        }
                    });
                    muxdrome_core::sign_with_output(
                        path,
                        AppOverrides::default(),
                        udid,
                        io,
                        progress,
                    )
                    .await
                    .map_err(|error| {
                        let message = error.to_string();
                        muxdrome_core::classify_sign_like(&message).unwrap_or(message)
                    })
                }),
                Err(error) => Err(format!("sign runtime failed: {error}")),
            };
            let _ = tx.send(result);
        })
        .map_err(|error| format!("sign worker failed: {error}"))?;
    rx.await
        .unwrap_or_else(|_| Err("sign worker dropped".into()))
}

#[cfg(test)]
mod tests {
    use super::sign_error_height;

    #[test]
    fn error_height_accounts_for_wrapped_and_explicit_lines() {
        let single = sign_error_height("Short error", 216.0);
        assert_eq!(single, 11.0 * 1.35);
        assert_eq!(sign_error_height("first\nsecond", 216.0), single * 2.0);
        assert!(sign_error_height(&"word ".repeat(40), 216.0) > single * 2.0);
    }
}
