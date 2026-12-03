//! What a channel's coordinator is told as its queue moves: one line per
//! entry that lands, fails or parks, each once, gathered into a notice at
//! most every [`GATHER`] so a busy queue doesn't start a turn per merge.
//!
//! ## Invariants
//!
//! - Each `(entry, outcome)` makes one line, however often its event is
//!   seen again (a stale entry run again, a mirrored queue polled).
//! - The first look at a repo's queue only learns what is there: its
//!   past is not news.
//! - Lines wait per coordinator; a coordinator with none gets nothing.
//! - A landed entry's line carries a [`queue_landed_line`] after it, so
//!   the coordinator's todos reported with its branch count as done.

use super::queue::state_of;
use aura_core_types::AgentId;
use aura_exec_merge_queue::MergeEntry;
use aura_exec_tools::todo::queue_landed_line;
use aura_ui::notice::QUEUE_CHANGES;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// How long lines gather before they go out as one notice.
pub(crate) const GATHER: Duration = Duration::from_secs(120);
/// Outcomes remembered, newest kept.
const REMEMBERED: usize = 2_000;

/// An outcome worth a line, and the line.
#[must_use]
pub(crate) fn outcome_line(entry: &MergeEntry) -> Option<(&'static str, String)> {
    let outcome = state_of(entry);
    let owner = entry.origin.agent_name.as_deref().unwrap_or("an agent");
    let pr = entry
        .pr
        .as_ref()
        .map_or(String::new(), |pr| format!("#{} ", pr.number));
    let id = &entry.id;
    let branch = &entry.branch;
    let line = match outcome {
        "landed" => {
            let merged: String = entry
                .merged
                .as_deref()
                .unwrap_or_default()
                .chars()
                .take(8)
                .collect();
            let line = format!("{id} landed: {pr}{owner} {branch} (merge {merged})");
            // The marker proves done the todos reported with this branch.
            match entry.merged.as_deref().filter(|merge| !merge.is_empty()) {
                Some(merge) => format!("{line}\n{}", queue_landed_line(branch, merge)),
                None => line,
            }
        }
        "failed" => {
            let why = entry
                .failure
                .as_ref()
                .map(|failure| failure.reason.clone())
                .or_else(|| entry.detail.clone())
                .unwrap_or_default();
            let why: String = why
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(160)
                .collect();
            format!("{id} failed: {pr}{owner} {branch}: {why}")
        }
        "parked" => {
            let why = entry.detail.as_deref().unwrap_or("waiting");
            let why: String = why.chars().take(160).collect();
            format!("{id} parked: {pr}{owner} {branch}: {why}")
        }
        _ => return None,
    };
    Some((outcome, line))
}

/// The lines waiting for each coordinator, and what was told already.
#[derive(Debug, Default)]
pub(crate) struct Notes {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    /// Repos looked at already
    seen_repos: HashSet<PathBuf>,
    /// `(entry, outcome)` told, oldest first
    told: VecDeque<(String, &'static str)>,
    told_set: HashSet<(String, &'static str)>,
    /// Lines waiting, per coordinator
    waiting: HashMap<AgentId, Vec<String>>,
}

impl Notes {
    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The queue of the repo `common` now holds `entries`: a line for
    /// each of `coordinators` per outcome not told yet. Returns whether
    /// lines started waiting where none did, so a notice should be
    /// scheduled.
    pub(crate) fn look(
        &self,
        common: &Path,
        entries: &[MergeEntry],
        coordinators: &[AgentId],
    ) -> bool {
        let mut inner = self.inner();
        let first = inner.seen_repos.insert(common.to_path_buf());
        let was_empty = inner.waiting.values().all(Vec::is_empty);
        for entry in entries {
            let Some((outcome, line)) = outcome_line(entry) else {
                continue;
            };
            let key = (entry.id.to_string(), outcome);
            if !inner.told_set.insert(key.clone()) {
                continue;
            }
            inner.told.push_back(key);
            if inner.told.len() > REMEMBERED {
                if let Some(old) = inner.told.pop_front() {
                    inner.told_set.remove(&old);
                }
            }
            if first {
                continue;
            }
            for coordinator in coordinators {
                inner
                    .waiting
                    .entry(*coordinator)
                    .or_default()
                    .push(line.clone());
            }
        }
        was_empty && inner.waiting.values().any(|lines| !lines.is_empty())
    }

    /// Every coordinator's waiting lines, taken.
    pub(crate) fn take(&self) -> Vec<(AgentId, Vec<String>)> {
        let mut inner = self.inner();
        inner
            .waiting
            .drain()
            .filter(|(_, lines)| !lines.is_empty())
            .collect()
    }
}

/// The one-line chat text and the prompt of a notice carrying `lines`.
///
/// The prompt is what the coordinator gets, tags and instructions
/// included. The chat draws it, once it starts a turn, through
/// [`aura_ui::notice::readable`]: a line per change, the tags and the
/// closing instructions left out. That happens only on display; the
/// prompt is never changed for it.
#[must_use]
pub(crate) fn notice_text(lines: &[String]) -> (String, String) {
    let shown = match lines {
        [one] => format!("Merge queue: {}", one.lines().next().unwrap_or_default()),
        _ => format!("Merge queue: {} changes", lines.len()),
    };
    let mut prompt = format!("{QUEUE_CHANGES}\n");
    for line in lines {
        prompt.push_str("- ");
        prompt.push_str(line);
        prompt.push('\n');
    }
    prompt.push_str(
        "\nUpdate your status from these if you track it; call queue_status for the whole \
         queue. Nothing here needs an answer.",
    );
    (shown, prompt)
}
