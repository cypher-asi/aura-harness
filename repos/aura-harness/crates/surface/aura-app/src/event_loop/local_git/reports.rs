//! What the local channels on a repo hear from its local git worker: a
//! note when main moves, when it gets blocked or unavailable for a new
//! reason, when that clears, and when a branch is checked out for review.
//! Notes are channel posts by the coordinator ([`post_note`]), which wake
//! no model.

use crate::event_loop::channels::post_note;
use crate::event_loop::subagents::AgentHub;
use crate::local_git::state::short;
use crate::local_git::{Moved, SyncKind, SyncState};
use aura_core_types::AgentId;
use aura_ui::UiCommand;
use std::sync::Weak;
use tokio::sync::mpsc;

/// Where a worker's notes go.
pub(crate) trait Report: Send + Sync {
    /// Post `text` in each of `channels`, `(channel id, coordinator)`.
    fn note(&self, channels: &[(String, AgentId)], text: String);
}

/// Notes posted in the hub's channels.
pub(crate) struct HubReport {
    pub(crate) hub: Weak<AgentHub>,
    pub(crate) commands: mpsc::Sender<UiCommand>,
}

impl Report for HubReport {
    fn note(&self, channels: &[(String, AgentId)], text: String) {
        let Some(hub) = self.hub.upgrade() else {
            return;
        };
        let commands = self.commands.clone();
        let channels = channels.to_vec();
        tokio::spawn(async move {
            for (channel_id, coordinator) in channels {
                let from = (coordinator, Vec::new());
                post_note(&hub, &commands, &channel_id, from, text.clone()).await;
            }
        });
    }
}

/// Notes dropped, for tests that don't read them.
#[cfg(test)]
pub(crate) struct NoReport;

#[cfg(test)]
impl Report for NoReport {
    fn note(&self, _: &[(String, AgentId)], _: String) {}
}

/// Whether `kind` is one the user may have to act on.
const fn is_trouble(kind: SyncKind) -> bool {
    matches!(kind, SyncKind::Blocked | SyncKind::Unavailable)
}

/// `reason` without its numbers, so a count going up is not news.
fn gist(reason: Option<&str>) -> String {
    reason
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_ascii_digit())
        .collect()
}

/// The note the move from `before` to `after` makes, having `moved` the
/// target; `None` when it is not news.
pub(crate) fn note_for(
    before: &SyncState,
    after: &SyncState,
    moved: Option<&Moved>,
) -> Option<String> {
    let target = &after.target;
    if let Some(moved) = moved {
        return Some(format!(
            "Local git: {target} fast-forwarded to {} ({} commit(s) from origin) in {}.",
            short(&moved.to),
            moved.commits,
            after.checkout.display()
        ));
    }
    if is_trouble(after.kind) {
        let same = before.kind == after.kind
            && gist(before.reason.as_deref()) == gist(after.reason.as_deref());
        if same {
            return None;
        }
        let reason = after.reason.as_deref().unwrap_or("no reason given");
        return Some(match after.kind {
            SyncKind::Unavailable => format!("Local git: {target} can't follow origin: {reason}."),
            _ => format!("Local git: {target} is blocked: {reason}. Nothing local was touched."),
        });
    }
    if is_trouble(before.kind) && after.kind == SyncKind::InSync {
        return Some(format!(
            "Local git: {target} is back in sync with origin at {}.",
            after.local.as_deref().map_or("?", short)
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn state(kind: SyncKind, reason: Option<&str>) -> SyncState {
        SyncState {
            kind,
            reason: reason.map(str::to_string),
            local: Some("0123456789".to_string()),
            ..SyncState::starting("main", PathBuf::from("/repo"))
        }
    }

    #[test]
    fn a_move_a_new_block_and_its_end_are_news() {
        let in_sync = state(SyncKind::InSync, None);
        let moved = Moved {
            from: None,
            to: "abcdef0123".to_string(),
            commits: 2,
        };
        let note = note_for(&in_sync, &in_sync, Some(&moved)).unwrap();
        assert!(
            note.contains("fast-forwarded to abcdef01 (2 commit(s)"),
            "{note}"
        );
        assert_eq!(note_for(&in_sync, &in_sync, None), None);

        let blocked = state(SyncKind::Blocked, Some("has 1 commit(s)"));
        let note = note_for(&in_sync, &blocked, None).unwrap();
        assert!(note.contains("blocked: has 1 commit(s)"), "{note}");
        let more = state(SyncKind::Blocked, Some("has 2 commit(s)"));
        assert_eq!(note_for(&blocked, &more, None), None, "a count is no news");
        let other = state(SyncKind::Blocked, Some("a merge is under way"));
        assert!(note_for(&blocked, &other, None).is_some());

        let note = note_for(&blocked, &in_sync, None).unwrap();
        assert!(note.contains("back in sync"), "{note}");
        let starting = state(SyncKind::Starting, None);
        assert_eq!(note_for(&starting, &in_sync, None), None);
    }
}
