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
//! - Output is taken in once, in time linear in its size: each whole
//!   line is split off and cleaned (what a terminal shows of a `\r`
//!   progress line, no escape sequences, tabs as spaces) as it arrives,
//!   so a view never cleans or splits it again.
//! - Output for a new attempt of an entry, or a part marked
//!   [`RunOutput::restart`], replaces what was held; each such start
//!   gets a new [`RunOutputView::generation`], which layout caches key
//!   on.

use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};

/// Lines of output the panel keeps per run: a whole first read of the
/// log (1 MB) of typical test output.
pub const RUN_LINES: usize = 20_000;

/// What a tab is drawn as.
const TAB: &str = "    ";

/// Part of a run's output, as the hub sends it.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunOutput {
    /// The attempt it is of
    pub attempt: u32,
    /// The text, which may end mid-line
    pub text: String,
    /// Bytes of the log before the first part, not sent
    pub skipped: u64,
    /// Where the whole log is, on the machine that ran it
    pub path: Option<String>,
    /// It starts the run's output over: the first part a new watch
    /// sends, read from the log's start again
    pub restart: bool,
}

/// A run's output as the panel holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunOutputView {
    /// The attempt it is of
    pub attempt: u32,
    /// Which start of the run's output this is; a new attempt or a
    /// restart gets another
    pub generation: u64,
    /// Its newest whole lines, cleaned
    pub lines: VecDeque<String>,
    /// The line it is in the middle of, as sent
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
        let Some(end) = self.partial.rfind('\n') else {
            return;
        };
        let tail = self.partial.split_off(end + 1);
        let whole = std::mem::replace(&mut self.partial, tail);
        // Lines that would be dropped at once are never cleaned.
        let count = whole.bytes().filter(|b| *b == b'\n').count();
        let skip = count.saturating_sub(RUN_LINES);
        self.dropped += skip;
        for line in whole.split_terminator('\n').skip(skip) {
            self.lines.push_back(clean_line(line).into_owned());
        }
        let extra = self.lines.len().saturating_sub(RUN_LINES);
        self.lines.drain(..extra);
        self.dropped += extra;
    }

    /// The unfinished line, cleaned, when there is one.
    #[must_use]
    pub fn partial_line(&self) -> Option<Cow<'_, str>> {
        (!self.partial.is_empty()).then(|| clean_line(&self.partial))
    }

    /// Line `index` of [`Self::shown`].
    #[must_use]
    pub fn line(&self, index: usize) -> Option<Cow<'_, str>> {
        match self.lines.get(index) {
            Some(line) => Some(Cow::Borrowed(line)),
            None if index == self.lines.len() => self.partial_line(),
            None => None,
        }
    }

    /// Every line it shows, cleaned, the unfinished one last.
    pub fn shown(&self) -> impl Iterator<Item = Cow<'_, str>> {
        let lines = self.lines.iter().map(|line| Cow::Borrowed(line.as_str()));
        lines.chain(self.partial_line())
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

/// `line` as a terminal leaves it on screen: what follows its last
/// carriage return (a progress line redrawn in place), without escape
/// sequences or other control characters, tabs as spaces.
fn clean_line(line: &str) -> Cow<'_, str> {
    let line = line.trim_end_matches('\r');
    let line = line.rsplit_once('\r').map_or(line, |(_, last)| last);
    if !line.chars().any(char::is_control) {
        return Cow::Borrowed(line);
    }
    Cow::Owned(crate::ansi::strip_ansi(line).replace('\t', TAB))
}

/// The output of each run a channel's merge runner panel follows, by
/// entry id.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MergeRunnerLogs {
    /// Each entry's run
    pub runs: HashMap<String, RunOutputView>,
    /// Starts of runs' output handed out, for the next generation
    generations: u64,
}

impl MergeRunnerLogs {
    /// Take in `output` for entry `entry_id`.
    pub fn apply(&mut self, entry_id: &str, output: RunOutput) {
        let fresh = self
            .runs
            .get(entry_id)
            .is_none_or(|run| run.attempt != output.attempt || output.restart);
        if fresh {
            self.generations += 1;
            let run = RunOutputView {
                attempt: output.attempt,
                generation: self.generations,
                ..RunOutputView::default()
            };
            self.runs.insert(entry_id.to_string(), run);
        }
        let Some(run) = self.runs.get_mut(entry_id) else {
            return;
        };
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
mod tests;
