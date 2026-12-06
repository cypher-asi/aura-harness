//! Where each member's branch is in the merge queue, for its row on the
//! SWARM tab: the one entry of its own that says most about it now.
//!
//! An entry under test beats one waiting, which beats the newest that
//! finished; a superseded entry (failed, then merged by a later push) is
//! history and never shown. Among entries of one kind the one that
//! changed last wins.

use crate::events::{MergeEntryView, MergeQueueView, MergeStateView};
use std::collections::HashMap;

/// Where a member's branch is in the merge queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeBadge {
    /// Under test: the step it is on (`build`) and how far the run is, in
    /// percent, when the live feed says
    Testing {
        step: Option<String>,
        percent: Option<u8>,
    },
    /// Waiting its turn, at `place` in line (1 runs next) when known
    Queued { place: Option<usize> },
    /// Waiting behind a broken target
    Parked,
    /// On the target branch
    Landed,
    /// Not merged; QUEUE says why
    Failed,
}

impl MergeBadge {
    /// How the row says it: `testing build 42%`, `queued #2`, `parked`,
    /// `landed`, `merge failed`.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Testing { step, percent } => {
                let mut said = String::from("testing");
                for part in [step.clone(), percent.map(|p| format!("{p}%"))]
                    .into_iter()
                    .flatten()
                {
                    said.push(' ');
                    said.push_str(&part);
                }
                said
            }
            Self::Queued { place: Some(place) } => format!("queued #{place}"),
            Self::Queued { place: None } => "queued".to_string(),
            Self::Parked => "parked".to_string(),
            Self::Landed => "landed".to_string(),
            Self::Failed => "merge failed".to_string(),
        }
    }
}

/// Each agent's badge, by hex id, from `queue` at `now` (Unix seconds).
/// `agent_of` names the agent an entry's agent label (its code or name)
/// is; an entry it names no one for is left out.
#[must_use]
pub fn merge_badges(
    queue: &MergeQueueView,
    now: i64,
    agent_of: &dyn Fn(&str) -> Option<String>,
) -> HashMap<String, MergeBadge> {
    let mut best: HashMap<String, &MergeEntryView> = HashMap::new();
    for entry in &queue.entries {
        if rank(entry).is_none() {
            continue;
        }
        let Some(agent) = entry.agent.as_deref().and_then(agent_of) else {
            continue;
        };
        let wins = best.get(&agent).is_none_or(|known| key(entry) > key(known));
        if wins {
            best.insert(agent, entry);
        }
    }
    best.into_iter()
        .filter_map(|(agent, entry)| Some((agent, badge_of(queue, entry, now)?)))
        .collect()
}

/// How much an entry says about its agent now: under test, waiting, or
/// finished; `None` for one superseded.
const fn rank(entry: &MergeEntryView) -> Option<u8> {
    match entry.state {
        MergeStateView::Running => Some(3),
        MergeStateView::Queued => Some(2),
        MergeStateView::Merged | MergeStateView::Failed => Some(1),
        MergeStateView::Superseded => None,
    }
}

/// What an entry is ordered by among its agent's: its rank, then when it
/// last changed (RFC 3339 sorts as text).
fn key(entry: &MergeEntryView) -> (Option<u8>, &str) {
    (rank(entry), entry.changed())
}

/// Where `entry` of `queue` is at `now` (Unix seconds); `None` for one
/// superseded.
#[must_use]
pub fn badge_of(queue: &MergeQueueView, entry: &MergeEntryView, now: i64) -> Option<MergeBadge> {
    let live = queue.live_of(&entry.id);
    Some(match entry.state {
        MergeStateView::Running => {
            let progress = live.and_then(|live| live.progress_at(now));
            MergeBadge::Testing {
                step: progress.as_ref().and_then(|p| p.stage.clone()),
                percent: progress.map(|p| percent(p.done)),
            }
        }
        MergeStateView::Queued if entry.parked => MergeBadge::Parked,
        MergeStateView::Queued => MergeBadge::Queued {
            place: live.and_then(|live| live.place),
        },
        MergeStateView::Merged => MergeBadge::Landed,
        MergeStateView::Failed => MergeBadge::Failed,
        MergeStateView::Superseded => return None,
    })
}

/// `done`, from 0 to 1, as a whole percent.
fn percent(done: f64) -> u8 {
    let percent = (done * 100.0).round().clamp(0.0, 100.0);
    // Within 0..=100, so the cast keeps it whole.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let percent = percent as u8;
    percent
}

#[cfg(test)]
mod tests;
