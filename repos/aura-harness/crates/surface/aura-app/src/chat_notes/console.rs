//! The consoles running in this process: their log lines not written
//! yet, and what their running steps show of the moment.

use super::KEPT_LOG_LINES;
use aura_ui::events::{BootLogLine, BootUpdate};
use std::collections::{BTreeMap, VecDeque};

/// The log lines of a running console not written yet, and what its
/// running steps show of the moment.
#[derive(Debug, Default)]
pub(super) struct OpenConsole {
    lines: VecDeque<BootLogLine>,
    /// Lines that came and went before being written
    dropped: usize,
    /// By step key
    moment: BTreeMap<String, StepMoment>,
}

/// A running step's latest progress and its wait, each with when it came
/// (ms since the epoch); a wait reworded keeps when it began.
#[derive(Debug, Default)]
struct StepMoment {
    progress: Option<(u64, BootUpdate)>,
    waiting: Option<(u64, BootUpdate)>,
}

impl OpenConsole {
    /// Hold what `update`, sent at `ts_ms`, shows of the moment. A step
    /// changing state drops its own: its wait has ended, and progress
    /// shows only while it runs and starts over when it runs again.
    pub(super) fn note_moment(&mut self, update: &BootUpdate, ts_ms: u64) {
        match update {
            BootUpdate::Progress { key, .. } => {
                self.moment.entry(key.clone()).or_default().progress =
                    Some((ts_ms, update.clone()));
            }
            BootUpdate::Waiting {
                key, what: Some(_), ..
            } => {
                let step = self.moment.entry(key.clone()).or_default();
                let since = step.waiting.as_ref().map_or(ts_ms, |(at, _)| *at);
                step.waiting = Some((since, update.clone()));
            }
            BootUpdate::Waiting {
                key, what: None, ..
            } => {
                if let Some(step) = self.moment.get_mut(key) {
                    step.waiting = None;
                }
            }
            BootUpdate::Stage { key, .. } => {
                self.moment.remove(key);
            }
            _ => {}
        }
    }

    /// What the running steps show of the moment, oldest first.
    pub(super) fn moment(&self) -> Vec<(u64, BootUpdate)> {
        let mut updates: Vec<(u64, BootUpdate)> = self
            .moment
            .values()
            .flat_map(|step| step.progress.iter().chain(&step.waiting).cloned())
            .collect();
        updates.sort_by_key(|(at, _)| *at);
        updates
    }

    pub(super) fn keep(&mut self, lines: &[BootLogLine]) {
        self.lines.extend(lines.iter().cloned());
        while self.lines.len() > KEPT_LOG_LINES {
            self.lines.pop_front();
            self.dropped += 1;
        }
    }

    /// The lines waiting, with a line saying how many were not kept.
    pub(super) fn pending(&self) -> Option<Vec<BootLogLine>> {
        if self.lines.is_empty() && self.dropped == 0 {
            return None;
        }
        let skipped = (self.dropped > 0).then(|| BootLogLine {
            stderr: false,
            text: format!("… {} earlier lines not kept", self.dropped),
        });
        Some(
            skipped
                .into_iter()
                .chain(self.lines.iter().cloned())
                .collect(),
        )
    }

    pub(super) fn take(&mut self) -> Option<Vec<BootLogLine>> {
        let pending = self.pending();
        self.lines.clear();
        self.dropped = 0;
        pending
    }
}
