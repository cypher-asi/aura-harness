//! What a channel's coordinator is told as its queue moves: one line per
//! entry that lands, fails or parks, each once, gathered into a notice at
//! most every [`GATHER`] so a busy queue doesn't start a turn per merge;
//! and a line in its chat as each run starts testing ([`started_line`]),
//! sent at once and starting no turn.
//!
//! ## Invariants
//!
//! - Each `(entry, outcome)` makes one line, however often its event is
//!   seen again (a stale entry run again, a mirrored queue polled); each
//!   `(entry, attempt)` started makes one too.
//! - The first look at a repo's queue only learns what is there: its
//!   past is not news.
//! - Lines wait per coordinator; a coordinator with none gets nothing.
//! - A landed entry's line carries a [`queue_landed_line`] after it, so
//!   the coordinator's todos shipped with its branch record the landing;
//!   a really failed one's (not cancelled, not superseded) a
//!   [`queue_failed_line`], which reopens them.

use super::queue::state_of;
use crate::event_loop::factory::view::{tested_on, THIS_COMPUTER};
use aura_core_types::AgentId;
use aura_exec_merge_queue::{FailureKind, MergeEntry, MergeStatus};
use aura_exec_tools::todo::{queue_failed_line, queue_landed_line};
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
            // The marker records the landing on the todos shipped with this branch.
            match entry.merged.as_deref().filter(|merge| !merge.is_empty()) {
                Some(merge) => format!("{line}\n{}", queue_landed_line(branch, merge)),
                None => line,
            }
        }
        "failed" => failed_line(entry, &format!("{pr}{owner} {branch}")),
        "parked" => {
            let why = entry.detail.as_deref().unwrap_or("waiting");
            let why: String = why.chars().take(160).collect();
            format!("{id} parked: {pr}{owner} {branch}: {why}")
        }
        _ => return None,
    };
    Some((outcome, line))
}

/// The line of `entry`, which failed, said as `who` (`#424 RUS271
/// aura/x`): its first line of why, then, unless a person cancelled it,
/// the marker that reopens the todos shipped with its branch.
fn failed_line(entry: &MergeEntry, who: &str) -> String {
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
    let line = format!("{} failed: {who}: {why}", entry.id);
    let cancelled = entry
        .failure
        .as_ref()
        .is_some_and(|failure| failure.kind == FailureKind::Cancelled);
    if cancelled {
        line
    } else {
        let marker = queue_failed_line(&entry.branch, entry.id.as_str());
        format!("{line}\n{marker}")
    }
}

/// A line for `entry`'s run starting, with its key: `started 1` for its
/// first attempt. `q830 started testing: #424 RUS271 aura/x on
/// aura-queue-8ca3 (waited 15 h 25 min)`; a later attempt says which it
/// is instead of the wait. `None` unless it is under test.
#[must_use]
pub(crate) fn started_line(entry: &MergeEntry) -> Option<(String, String)> {
    if entry.status != MergeStatus::Running {
        return None;
    }
    let started = entry.started_at?;
    let owner = entry.origin.agent_name.as_deref().unwrap_or("an agent");
    let pr = entry
        .pr
        .as_ref()
        .map_or(String::new(), |pr| format!("#{} ", pr.number));
    let on = tested_on(entry).unwrap_or_else(|| THIS_COMPUTER.to_string());
    let after = if entry.attempts > 1 {
        format!("attempt {}", entry.attempts)
    } else {
        format!("waited {}", span(started - entry.enqueued_at))
    };
    let (id, branch) = (&entry.id, &entry.branch);
    Some((
        format!("started {}", entry.attempts),
        format!("{id} started testing: {pr}{owner} {branch} on {on} ({after})"),
    ))
}

/// `took` as a wait is said: `under a minute`, `25 min`, `15 h 25 min`,
/// `2 d 3 h`.
fn span(took: chrono::Duration) -> String {
    let minutes = took.num_minutes().max(0);
    match (minutes / 1_440, minutes % 1_440 / 60, minutes % 60) {
        (0, 0, 0) => "under a minute".to_string(),
        (0, 0, m) => format!("{m} min"),
        (0, h, m) => format!("{h} h {m} min"),
        (d, h, _) => format!("{d} d {h} h"),
    }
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
    /// `(entry, what)` told, oldest first: an outcome, or `started N`
    told: VecDeque<(String, String)>,
    told_set: HashSet<(String, String)>,
    /// Lines waiting, per coordinator
    waiting: HashMap<AgentId, Vec<String>>,
    /// Runs started, a line for each coordinator, to send at once
    starting: Vec<(AgentId, String)>,
}

impl Inner {
    /// Whether `(id, what)` is told for the first time; remembers it.
    fn first_time(&mut self, id: String, what: String) -> bool {
        let key = (id, what);
        if !self.told_set.insert(key.clone()) {
            return false;
        }
        self.told.push_back(key);
        if self.told.len() > REMEMBERED {
            if let Some(old) = self.told.pop_front() {
                self.told_set.remove(&old);
            }
        }
        true
    }
}

impl Notes {
    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The queue of the repo `common` now holds `entries`: a line for
    /// each of `coordinators` per outcome not told yet, and one per run
    /// started not told yet ([`Notes::take_starts`]). Returns whether
    /// outcome lines started waiting where none did, so a notice should
    /// be scheduled.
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
            if let Some((outcome, line)) = outcome_line(entry) {
                if inner.first_time(entry.id.to_string(), outcome.to_string()) && !first {
                    for coordinator in coordinators {
                        let waiting = inner.waiting.entry(*coordinator).or_default();
                        waiting.push(line.clone());
                    }
                }
            }
            if let Some((started, line)) = started_line(entry) {
                if inner.first_time(entry.id.to_string(), started) && !first {
                    let lines = coordinators.iter().map(|to| (*to, line.clone()));
                    inner.starting.extend(lines);
                }
            }
        }
        was_empty && inner.waiting.values().any(|lines| !lines.is_empty())
    }

    /// The runs started since last asked, a line for each coordinator,
    /// taken: they go out at once, as chat lines that start no turn.
    pub(crate) fn take_starts(&self) -> Vec<(AgentId, String)> {
        std::mem::take(&mut self.inner().starting)
    }

    /// A line for each of `coordinators` per stall of `found` not told
    /// yet ([`crate::event_loop::factory::stall::stalls`]), to send at
    /// once: each `(entry, key)` once, so a line that stays idle, or a
    /// step that stays quiet, is told once and not on every look.
    pub(crate) fn stalled(
        &self,
        found: &[crate::event_loop::factory::stall::Stall],
        coordinators: &[AgentId],
    ) -> Vec<(AgentId, String)> {
        let mut inner = self.inner();
        let mut lines = Vec::new();
        for stall in found {
            if inner.first_time(stall.id.clone(), stall.key.clone()) {
                lines.extend(coordinators.iter().map(|to| (*to, stall.line.clone())));
            }
        }
        lines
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

#[cfg(test)]
mod tests;
