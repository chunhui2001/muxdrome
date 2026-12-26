//! Vendored JetBrains Maple Mono Regular for the Logs window.
//!
//! JetBrains Mono Latin plus Maple Mono CJK (2:1), no ligatures.
//! Source: SpaceTimee/Fusion-JetBrainsMapleMono 1.2304.79
//! (`JetBrainsMapleMono-XX-XX-NL-XX` Regular).
//! License: SIL OFL 1.1, see `crates/gui/assets/fonts/OFL.txt`.

/// Font family name stored in the TTF `name` table.
pub const FAMILY: &str = "JetBrains Maple Mono";

/// Regular face bytes. Dual-width CJK (one han ≈ two ASCII cells).
pub const BYTES: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMapleMono-Regular.ttf");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ttf_is_sfnt_and_named() {
        assert_eq!(&BYTES[..4], &[0, 1, 0, 0]);
        assert_eq!(FAMILY, "JetBrains Maple Mono");
        assert!(BYTES.len() > 1_000_000);
    }
}
