//! The merge runner's panel: each run's whole output, as the hub reads
//! the run's log while the panel is open (`docs/merge-queue-runner.md`
//! §4, "Seeing a run live"). The queue itself, its entries and their
//! steps, come with [`super::merge_queue::MergeQueueView`].
//!
//! ## Invariants
//!
//! - A run keeps its newest [`RUN_LINES`] lines; what is dropped, or
//!   was never sent, is counted, so the panel can say how much the full
//!   log has before them.
//! - Output for a new attempt of an entry replaces the old attempt's.

use std::collections::{HashMap, VecDeque};

/// Lines of output the panel keeps per run.
pub const RUN_LINES: usize = 5000;

/// Part of a run's output, as the hub sends it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunOutput {
    /// The attempt it is of
    pub attempt: u32,
    /// The text, which may end mid-line
    pub text: String,
    /// Bytes of the log before the first part, not sent
    pub skipped: u64,
    /// Where the whole log is, on the machine that ran it
    pub path: Option<String>,
}

/// A run's output as the panel holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunOutputView {
    /// The attempt it is of
    pub attempt: u32,
    /// Its newest whole lines
    pub lines: VecDeque<String>,
    /// The line it is in the middle of
    pub partial: String,
    /// Lines dropped from the front
    pub dropped: usize,
    /// Whether the log has more before what was sent
    pub cut: bool,
    /// Where the whole log is
    pub path: Option<String>,
}

impl RunOutputView {
    /// Add `text` to the end.
    pub fn push(&mut self, text: &str) {
        self.partial.push_str(text);
        while let Some(end) = self.partial.find('\n') {
            let line: String = self.partial.drain(..=end).collect();
            self.lines
                .push_back(line.trim_end_matches(['\n', '\r']).to_string());
        }
        while self.lines.len() > RUN_LINES {
            self.lines.pop_front();
            self.dropped += 1;
        }
    }

    /// Every line it shows, the unfinished one last.
    pub fn shown(&self) -> impl Iterator<Item = &str> {
        let partial = (!self.partial.is_empty()).then_some(self.partial.as_str());
        self.lines.iter().map(String::as_str).chain(partial)
    }

    /// How many lines [`Self::shown`] gives.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lines.len() + usize::from(!self.partial.is_empty())
    }

    /// Whether it has no output yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether lines before the first shown are left out.
    #[must_use]
    pub const fn has_earlier(&self) -> bool {
        self.cut || self.dropped > 0
    }
}

/// The output of each run a channel's merge runner panel follows, by
/// entry id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeRunnerLogs {
    /// Each entry's run
    pub runs: HashMap<String, RunOutputView>,
}

impl MergeRunnerLogs {
    /// Take in `output` for entry `entry_id`.
    pub fn apply(&mut self, entry_id: &str, output: RunOutput) {
        let run = self.runs.entry(entry_id.to_string()).or_default();
        if run.attempt != output.attempt {
            *run = RunOutputView {
                attempt: output.attempt,
                ..RunOutputView::default()
            };
        }
        if output.skipped > 0 && run.is_empty() {
            run.cut = true;
        }
        if output.path.is_some() {
            run.path = output.path;
        }
        run.push(&output.text);
    }

    /// Entry `entry_id`'s run, once any of its output came.
    #[must_use]
    pub fn run(&self, entry_id: &str) -> Option<&RunOutputView> {
        self.runs.get(entry_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(attempt: u32, text: &str) -> RunOutput {
        RunOutput {
            attempt,
            text: text.to_string(),
            ..RunOutput::default()
        }
    }

    #[test]
    fn output_splits_into_lines_across_parts_and_keeps_the_newest() {
        let mut logs = MergeRunnerLogs::default();
        logs.apply("q3", output(1, "── q3\ntest a ... o"));
        logs.apply("q3", output(1, "k\ntest b"));
        let run = logs.run("q3").unwrap_or_else(|| panic!("no run"));
        let shown: Vec<&str> = run.shown().collect();
        assert_eq!(shown, ["── q3", "test a ... ok", "test b"]);
        assert!(!run.has_earlier());

        let many: String = (0..RUN_LINES + 3).map(|n| format!("line {n}\n")).collect();
        logs.apply("q3", output(1, &many));
        let run = logs.run("q3").unwrap_or_else(|| panic!("no run"));
        assert_eq!(run.len(), RUN_LINES);
        assert!(run.has_earlier());
        assert_eq!(
            run.shown().last(),
            Some(&*format!("line {}", RUN_LINES + 2))
        );
    }

    #[test]
    fn a_new_attempt_starts_over_and_a_cut_log_says_so() {
        let mut logs = MergeRunnerLogs::default();
        logs.apply("q3", output(1, "first try\n"));
        let cut = RunOutput {
            skipped: 4096,
            path: Some("/work/logs/q3-2.log".to_string()),
            ..output(2, "second try\n")
        };
        logs.apply("q3", cut);
        let run = logs.run("q3").unwrap_or_else(|| panic!("no run"));
        assert_eq!(run.shown().collect::<Vec<_>>(), ["second try"]);
        assert!(run.cut);
        assert_eq!(run.path.as_deref(), Some("/work/logs/q3-2.log"));
    }
}
