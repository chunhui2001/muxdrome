//! stderr logger plus an in-memory ring for the live Logs window.
//!
//! Default `info` must not print passwords, tokens, cookies, or p12.
//! stderr stays the env_logger line (`timestamp level module::file:line message`).
//! The window uses a gutter seq plus a tidied body line.

use std::collections::VecDeque;
use std::io::{self, Write};
use std::sync::{Mutex, OnceLock};

use env_logger::Env;
use log::Level;

const CAP: usize = 1000;
const MODULE_WIDTH: usize = 8;
const MIN_GUTTER_DIGITS: usize = 4;

struct LogEntry {
    seq: u64,
    time: String,
    level: Level,
    module: String,
    message: String,
}

/// One log row for the Logs window: seq lives in the gutter, not the body.
#[derive(Clone, Debug)]
pub struct DisplayLine {
    pub seq: u64,
    pub time: String,
    pub level: Level,
    pub module: String,
    pub message: String,
}

impl DisplayLine {
    fn from_entry(entry: &LogEntry) -> Self {
        Self {
            seq: entry.seq,
            time: entry.time.clone(),
            level: entry.level,
            module: short_module(&entry.module),
            message: entry.message.clone(),
        }
    }

    /// Body without the seq: `HH:MM:SS.mmm  INFO   module   message`.
    pub fn body(&self) -> String {
        format_body_line(&self.time, self.level, &self.module, &self.message)
    }
}

struct LogRing {
    lines: VecDeque<LogEntry>,
    generation: u64,
    next_seq: u64,
}

impl LogRing {
    fn new() -> Self {
        Self {
            lines: VecDeque::with_capacity(CAP),
            generation: 0,
            next_seq: 1,
        }
    }

    fn push(&mut self, mut entry: LogEntry) {
        entry.message = strip_ansi(&entry.message);
        if entry.message.is_empty() {
            return;
        }
        entry.seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        if self.lines.len() == CAP {
            self.lines.pop_front();
        }
        self.lines.push_back(entry);
        self.generation = self.generation.wrapping_add(1);
    }

    fn snapshot(&self) -> (u64, Vec<DisplayLine>) {
        (
            self.generation,
            self.lines.iter().map(DisplayLine::from_entry).collect(),
        )
    }
}

fn ring() -> &'static Mutex<LogRing> {
    static RING: OnceLock<Mutex<LogRing>> = OnceLock::new();
    RING.get_or_init(|| Mutex::new(LogRing::new()))
}

fn lock_ring() -> std::sync::MutexGuard<'static, LogRing> {
    ring()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Current generation and a copy of the display lines (oldest first).
pub fn snapshot() -> (u64, Vec<DisplayLine>) {
    lock_ring().snapshot()
}

/// Empty the Logs window ring. Seq starts again at 1.
pub fn clear() {
    let mut ring = lock_ring();
    ring.lines.clear();
    ring.next_seq = 1;
    ring.generation = ring.generation.wrapping_add(1);
}

/// Body of the line with `seq`, if it is still on screen.
pub fn line_body(lines: &[DisplayLine], seq: u64) -> Option<String> {
    lines
        .iter()
        .find(|line| line.seq == seq)
        .map(DisplayLine::body)
}

/// Inclusive row range in the Logs window (click, Shift-click, select all).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineSelection {
    pub anchor: Option<u64>,
    pub end: Option<u64>,
}

impl LineSelection {
    /// Plain click: one line, new anchor.
    pub fn click(&mut self, seq: u64) {
        self.anchor = Some(seq);
        self.end = None;
    }

    /// Shift-click: range from the anchor (or this line if none).
    pub fn shift_click(&mut self, seq: u64) {
        if self.anchor.is_none() {
            self.anchor = Some(seq);
        }
        self.end = Some(seq);
    }

    /// First through last displayed line.
    pub fn select_all(&mut self, lines: &[DisplayLine]) {
        self.anchor = lines.first().map(|line| line.seq);
        self.end = lines.last().map(|line| line.seq);
        if self.anchor == self.end {
            self.end = None;
        }
    }

    #[cfg(any(test, feature = "gpui"))]
    pub fn is_empty(&self) -> bool {
        self.anchor.is_none()
    }

    fn index_of(lines: &[DisplayLine], seq: u64) -> Option<usize> {
        lines.iter().position(|line| line.seq == seq)
    }

    fn bounds(&self, lines: &[DisplayLine]) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        let start = Self::index_of(lines, anchor)?;
        let end = match self.end {
            Some(seq) => Self::index_of(lines, seq)?,
            None => start,
        };
        Some(if start <= end {
            (start, end)
        } else {
            (end, start)
        })
    }

    /// Whether `seq` sits in the current display-order range.
    pub fn contains(&self, lines: &[DisplayLine], seq: u64) -> bool {
        let Some((lo, hi)) = self.bounds(lines) else {
            return false;
        };
        let Some(index) = Self::index_of(lines, seq) else {
            return false;
        };
        index >= lo && index <= hi
    }

    /// Selected bodies joined by newlines; all lines if nothing is highlighted.
    pub fn copy_text(&self, lines: &[DisplayLine]) -> String {
        let slice = match self.bounds(lines) {
            Some((lo, hi)) => &lines[lo..=hi],
            None => lines,
        };
        slice
            .iter()
            .map(DisplayLine::body)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Drop the range if the ring no longer holds the anchor.
    pub fn retain(&mut self, lines: &[DisplayLine]) {
        if let Some(anchor) = self.anchor {
            if Self::index_of(lines, anchor).is_none() {
                *self = Self::default();
                return;
            }
        }
        if let Some(end) = self.end {
            if Self::index_of(lines, end).is_none() {
                self.end = None;
            }
        }
    }
}

/// Pixel slack when deciding the scrollbar is at the bottom.
pub const SCROLL_BOTTOM_SLACK: f32 = 4.0;

/// True when the vertical thumb is at (or within slack of) the end.
///
/// `offset_from_top` is how far the viewport has moved down from the start.
/// `max_scroll` is `content_height - viewport_height` (zero if content fits).
pub fn scrollbar_at_bottom(offset_from_top: f32, max_scroll: f32) -> bool {
    let max = max_scroll.max(0.0);
    max <= SCROLL_BOTTOM_SLACK || offset_from_top >= max - SCROLL_BOTTOM_SLACK
}

/// Digit count for the gutter, at least 4.
pub fn gutter_digits(max_seq: u64) -> usize {
    let digits = if max_seq == 0 {
        1
    } else {
        max_seq.ilog10() as usize + 1
    };
    digits.max(MIN_GUTTER_DIGITS)
}

/// Byte range of the level token on a body line, if any.
#[cfg(any(test, feature = "gpui"))]
pub fn level_span(line: &str) -> Option<(std::ops::Range<usize>, Level)> {
    let mut parts = line.split_whitespace();
    let _time = parts.next()?;
    let level_str = parts.next()?;
    let level = match level_str {
        "ERROR" => Level::Error,
        "WARN" => Level::Warn,
        "INFO" => Level::Info,
        "DEBUG" => Level::Debug,
        "TRACE" => Level::Trace,
        _ => return None,
    };
    let start = line.find(level_str)?;
    Some((start..start + level_str.len(), level))
}

fn format_body_line(time: &str, level: Level, module: &str, message: &str) -> String {
    format!(
        "{time}  {level:<5}  {module:<MODULE_WIDTH$}  {}",
        strip_ansi(message)
    )
}

/// Drop CSI color/style sequences (`ESC[…m`). The Logs window is not a TTY.
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            while chars.next().is_some_and(|c| c != 'm') {}
            continue;
        }
        out.push(ch);
    }
    out
}

fn short_module(path: &str) -> String {
    let name = path
        .rsplit("::")
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("-");
    name.chars().take(MODULE_WIDTH).collect()
}

fn clock_hms_millis(rfc3339: &str) -> String {
    match rfc3339.split_once('T') {
        Some((_, rest)) => rest.trim_end_matches('Z').chars().take(12).collect(),
        None => rfc3339.chars().take(12).collect(),
    }
}

struct Tee {
    stderr: io::Stderr,
}

impl Write for Tee {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = self.stderr.write_all(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stderr.flush()
    }
}

pub fn init() {
    env_logger::Builder::from_env(Env::default().default_filter_or("info"))
        .format(|buf, record| {
            let ts = buf.timestamp_millis();
            lock_ring().push(LogEntry {
                seq: 0,
                time: clock_hms_millis(&ts.to_string()),
                level: record.level(),
                module: record.module_path().unwrap_or("-").to_string(),
                message: strip_ansi(&record.args().to_string()),
            });
            writeln!(
                buf,
                "{} {:<5} {}::{}:{} {}",
                ts,
                record.level(),
                record.module_path().unwrap_or("-"),
                record.file().unwrap_or("-"),
                record.line().unwrap_or(0),
                record.args()
            )
        })
        .target(env_logger::Target::Pipe(Box::new(Tee {
            stderr: io::stderr(),
        })))
        .init();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_ring<T>(f: impl FnOnce() -> T) -> T {
        static TEST: Mutex<()> = Mutex::new(());
        let _guard = TEST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        {
            let mut ring = lock_ring();
            ring.lines.clear();
            ring.generation = 0;
            ring.next_seq = 1;
        }
        f()
    }

    fn push_message(message: &str) {
        lock_ring().push(LogEntry {
            seq: 0,
            time: "22:31:04.120".into(),
            level: Level::Info,
            module: "muxdrome_core::login".into(),
            message: message.into(),
        });
    }

    #[test]
    fn ring_appends_and_snapshots() {
        with_ring(|| {
            push_message("one");
            push_message("two");
            let (gen, lines) = snapshot();
            assert_eq!(gen, 2);
            assert_eq!(lines.len(), 2);
            assert!(lines[0].body().contains("one"));
            assert!(lines[1].body().contains("two"));
        });
    }

    #[test]
    fn clear_empties_ring_and_bumps_generation() {
        with_ring(|| {
            push_message("one");
            let (gen, lines) = snapshot();
            assert_eq!(lines.len(), 1);
            clear();
            let (next, lines) = snapshot();
            assert!(lines.is_empty());
            assert_ne!(next, gen);
            push_message("two");
            let (_, lines) = snapshot();
            assert_eq!(lines.len(), 1);
            assert_eq!(lines[0].seq, 1);
            assert!(lines[0].body().contains("two"));
        });
    }

    #[test]
    fn body_omits_seq_and_file() {
        let line = DisplayLine {
            seq: 12,
            time: "22:31:04.120".into(),
            level: Level::Info,
            module: short_module("muxdrome_core::login"),
            message: "trying anisette_url https://example".into(),
        };
        let body = line.body();
        assert!(body.starts_with("22:31:04.120  INFO "));
        assert!(!body.contains("  12  "));
        assert!(body.contains("login"));
        assert!(body.contains("trying anisette_url https://example"));
        assert!(!body.contains(".rs:"));
        assert!(!body.contains("muxdrome_core::"));
    }

    #[test]
    fn ring_drops_oldest_without_reusing_numbers() {
        with_ring(|| {
            for i in 0..(CAP + 3) {
                push_message(&format!("line-{i}"));
            }
            let (gen, lines) = snapshot();
            assert_eq!(gen, (CAP + 3) as u64);
            assert_eq!(lines.len(), CAP);
            assert_eq!(lines[0].seq, 4);
            assert_eq!(lines.last().map(|line| line.seq), Some((CAP + 3) as u64));
            assert!(lines[0].message.contains("line-3"));
            assert!(lines.last().unwrap().message.contains("line-1002"));
        });
    }

    #[test]
    fn scrollbar_at_bottom_follows_only_near_the_end() {
        assert!(scrollbar_at_bottom(0.0, 0.0));
        assert!(scrollbar_at_bottom(0.0, 3.0));
        assert!(scrollbar_at_bottom(196.0, 200.0));
        assert!(!scrollbar_at_bottom(100.0, 200.0));
        assert!(!scrollbar_at_bottom(0.0, 200.0));
    }

    #[test]
    fn gutter_digits_are_at_least_four_then_grow() {
        assert_eq!(gutter_digits(12), 4);
        assert_eq!(gutter_digits(9999), 4);
        assert_eq!(gutter_digits(10000), 5);
    }

    #[test]
    fn level_span_finds_info_token() {
        let body = format_body_line("22:31:04.120", Level::Info, "login", "hello");
        let (range, level) = level_span(&body).expect("level");
        assert_eq!(level, Level::Info);
        assert_eq!(&body[range], "INFO");
    }

    #[test]
    fn tee_does_not_push_raw_stderr() {
        with_ring(|| {
            let mut tee = Tee {
                stderr: io::stderr(),
            };
            tee.write_all(b"first\nsecond\n").unwrap();
            let (_, lines) = snapshot();
            assert!(lines.is_empty());
        });
    }

    #[test]
    fn clock_strips_rfc3339_to_hms() {
        assert_eq!(clock_hms_millis("2026-12-26T22:31:04.120Z"), "22:31:04.120");
    }

    #[test]
    fn strip_ansi_keeps_cjk() {
        assert_eq!(
            strip_ansi("team \u{1b}[32m张 春晖\u{1b}[0m id Y2N8B86PXV"),
            "team 张 春晖 id Y2N8B86PXV"
        );
        assert_eq!(strip_ansi("plain"), "plain");
        assert_eq!(strip_ansi("\u{1b}[0m"), "");
    }

    #[test]
    fn ring_strips_ansi_from_message() {
        with_ring(|| {
            push_message("team \u{1b}[32m张 春晖\u{1b}[0m id Y2N8B86PXV");
            let (_, lines) = snapshot();
            assert_eq!(lines[0].message, "team 张 春晖 id Y2N8B86PXV");
            let body = lines[0].body();
            assert!(body.contains("张 春晖"));
            assert!(!body.contains("[32m"));
            assert!(!body.contains("[0m"));
            assert!(!body.contains('\u{1b}'));
        });
    }

    fn selection_lines() -> Vec<DisplayLine> {
        vec![
            DisplayLine {
                seq: 4,
                time: "22:31:04.120".into(),
                level: Level::Info,
                module: "login".into(),
                message: "one".into(),
            },
            DisplayLine {
                seq: 7,
                time: "22:31:04.121".into(),
                level: Level::Info,
                module: "login".into(),
                message: "mid".into(),
            },
            DisplayLine {
                seq: 12,
                time: "22:31:04.122".into(),
                level: Level::Error,
                module: "login".into(),
                message: "two".into(),
            },
        ]
    }

    #[test]
    fn click_selects_one_line() {
        let lines = selection_lines();
        let mut selection = LineSelection::default();
        selection.click(7);
        assert!(selection.contains(&lines, 7));
        assert!(!selection.contains(&lines, 4));
        assert!(!selection.contains(&lines, 12));
        assert!(selection.copy_text(&lines).contains("mid"));
        assert!(!selection.copy_text(&lines).contains("one"));
    }

    #[test]
    fn shift_click_selects_an_inclusive_range_both_ways() {
        let lines = selection_lines();
        let mut selection = LineSelection::default();
        selection.click(4);
        selection.shift_click(12);
        assert!(selection.contains(&lines, 4));
        assert!(selection.contains(&lines, 7));
        assert!(selection.contains(&lines, 12));
        selection.click(12);
        selection.shift_click(4);
        assert!(selection.contains(&lines, 4));
        assert!(selection.contains(&lines, 12));
        let text = selection.copy_text(&lines);
        assert!(text.contains("one"));
        assert!(text.contains("two"));
        assert!(text.contains('\n'));
    }

    #[test]
    fn select_all_covers_first_through_last() {
        let lines = selection_lines();
        let mut selection = LineSelection::default();
        selection.select_all(&lines);
        assert!(selection.contains(&lines, 4));
        assert!(selection.contains(&lines, 12));
        assert_eq!(
            selection.copy_text(&lines),
            LineSelection::default().copy_text(&lines)
        );
    }

    #[test]
    fn retain_clears_when_the_anchor_leaves_the_ring() {
        let lines = selection_lines();
        let mut selection = LineSelection::default();
        selection.click(7);
        selection.shift_click(12);
        selection.retain(&lines[2..]);
        assert!(selection.is_empty());
    }
}
