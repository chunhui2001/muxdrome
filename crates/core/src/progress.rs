//! Sign / install progress events.
//!
//! Core emits [`Progress`] through a [`ProgressCallback`]; front ends decide
//! how to show it (CLI: one log line per event; GUI: a progress bar later).
//! Events never carry account data, tokens, or certificate material.

use std::fmt;
use std::sync::{Arc, Mutex};

/// Receives progress events. Must be cheap and must not block.
pub type ProgressCallback = Arc<dyn Fn(&Progress) + Send + Sync>;

/// Callback that drops every event.
pub fn no_progress() -> ProgressCallback {
    Arc::new(|_| {})
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignStage {
    Connecting,
    RegisteringDevice,
    Certificate,
    AppIds,
    Profiles,
    BundlePrepared,
    Codesign,
    Packaging,
    Signed,
}

impl SignStage {
    /// Map an isideload `sign_app` progress point to a stage.
    pub fn from_isideload(value: f32) -> Self {
        if value < 0.125 {
            Self::Certificate
        } else if value < 0.175 {
            Self::AppIds
        } else if value < 0.25 {
            Self::Profiles
        } else if value < 0.35 {
            Self::BundlePrepared
        } else {
            Self::Codesign
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Connecting => "connecting Apple ID account",
            Self::RegisteringDevice => "registering device on the developer team",
            Self::Certificate => "development certificate ready",
            Self::AppIds => "App IDs configured",
            Self::Profiles => "provisioning profiles acquired",
            Self::BundlePrepared => "app bundle prepared",
            Self::Codesign => "code signing",
            Self::Packaging => "packing signed IPA",
            Self::Signed => "signed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallStage {
    Checking,
    SelectingDevice,
    Uploading,
    Installing,
}

impl InstallStage {
    fn label(self) -> &'static str {
        match self {
            Self::Checking => "checking signed package",
            Self::SelectingDevice => "selecting USB device",
            Self::Uploading => "uploading",
            Self::Installing => "installing",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Sign(SignStage),
    InstallStage(InstallStage),
    /// Install percentage 0..=100. isideload reports upload as 0–70 and
    /// installation_proxy as 70–100.
    InstallPercent(u8),
}

impl fmt::Display for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sign(stage) => write!(f, "sign: {}", stage.label()),
            Self::InstallStage(stage) => write!(f, "install: {}", stage.label()),
            Self::InstallPercent(percent) => {
                let phase = if *percent < 70 {
                    InstallStage::Uploading
                } else {
                    InstallStage::Installing
                };
                write!(f, "install progress {percent}% ({})", phase.label())
            }
        }
    }
}

/// Drops repeated sign stages so one stage is reported once.
pub(crate) struct SignStages {
    last: Mutex<Option<SignStage>>,
    callback: ProgressCallback,
}

impl SignStages {
    pub(crate) fn new(callback: ProgressCallback) -> Self {
        Self {
            last: Mutex::new(None),
            callback,
        }
    }

    pub(crate) fn report(&self, stage: SignStage) {
        let mut last = self.last.lock().expect("sign stages");
        if *last == Some(stage) {
            return;
        }
        *last = Some(stage);
        drop(last);
        (self.callback)(&Progress::Sign(stage));
    }
}

/// Turns raw install percentages into readable, monotonic steps.
///
/// Emits when the value rises by at least `step` points, and always for 100.
/// Values that go backwards or exceed 100 are clamped / ignored.
#[derive(Debug)]
pub struct PercentThrottle {
    step: u8,
    last: Option<u8>,
}

impl PercentThrottle {
    pub fn new(step: u8) -> Self {
        Self {
            step: step.max(1),
            last: None,
        }
    }

    /// Returns the percent to emit, if any.
    pub fn accept(&mut self, raw: u64) -> Option<u8> {
        let value = raw.min(100) as u8;
        let emit = match self.last {
            None => true,
            Some(last) if value <= last => false,
            Some(_) if value == 100 => true,
            Some(last) => value >= last.saturating_add(self.step),
        };
        if emit {
            self.last = Some(value);
            Some(value)
        } else {
            None
        }
    }

    /// Emit 100 once if it has not been emitted yet. Call only after success.
    pub fn finish(&mut self) -> Option<u8> {
        if self.last == Some(100) {
            None
        } else {
            self.last = Some(100);
            Some(100)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(throttle: &mut PercentThrottle, values: &[u64]) -> Vec<u8> {
        values
            .iter()
            .filter_map(|value| throttle.accept(*value))
            .collect()
    }

    #[test]
    fn percent_is_monotonic_and_throttled() {
        let mut throttle = PercentThrottle::new(10);
        let out = feed(
            &mut throttle,
            &[0, 1, 3, 9, 10, 12, 8, 25, 24, 40, 69, 70, 71, 85, 90, 99],
        );
        assert_eq!(out, vec![0, 10, 25, 40, 69, 85, 99]);
        assert!(out.windows(2).all(|pair| pair[0] <= pair[1]), "{out:?}");
    }

    #[test]
    fn finish_reaches_100_once() {
        let mut throttle = PercentThrottle::new(10);
        feed(&mut throttle, &[0, 50, 99]);
        assert_eq!(throttle.finish(), Some(100));
        assert_eq!(throttle.finish(), None);
        assert_eq!(throttle.accept(100), None);
    }

    #[test]
    fn reported_100_is_not_repeated_by_finish() {
        let mut throttle = PercentThrottle::new(10);
        let out = feed(&mut throttle, &[0, 95, 100, 100]);
        assert_eq!(out, vec![0, 95, 100]);
        assert_eq!(throttle.finish(), None);
    }

    #[test]
    fn values_above_100_are_clamped() {
        let mut throttle = PercentThrottle::new(10);
        assert_eq!(throttle.accept(250), Some(100));
        assert_eq!(throttle.accept(250), None);
    }

    #[test]
    fn sign_stages_map_isideload_points_and_dedupe() {
        assert_eq!(SignStage::from_isideload(0.1), SignStage::Certificate);
        assert_eq!(SignStage::from_isideload(0.15), SignStage::AppIds);
        assert_eq!(SignStage::from_isideload(0.2), SignStage::Profiles);
        assert_eq!(SignStage::from_isideload(0.3), SignStage::BundlePrepared);
        assert_eq!(SignStage::from_isideload(0.4), SignStage::Codesign);
        assert_eq!(SignStage::from_isideload(0.5), SignStage::Codesign);

        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let stages = SignStages::new(Arc::new(move |event| {
            sink.lock().unwrap().push(*event);
        }));
        for value in [0.1, 0.15, 0.2, 0.3, 0.4, 0.5] {
            stages.report(SignStage::from_isideload(value));
        }
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 5, "{seen:?}");
    }

    #[test]
    fn display_lines_carry_no_account_data() {
        let line = Progress::InstallPercent(40).to_string();
        assert_eq!(line, "install progress 40% (uploading)");
        let line = Progress::InstallPercent(85).to_string();
        assert_eq!(line, "install progress 85% (installing)");
        let line = Progress::Sign(SignStage::Codesign).to_string();
        assert_eq!(line, "sign: code signing");
    }
}
