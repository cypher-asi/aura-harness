//! What the local channels on a repo hear from its local git worker: a
//! note when main moves, when a diverged main is recovered, when it gets
//! blocked or unavailable for a new reason, when that clears, when member
//! branches are swept, and when a branch is checked out for review.
//! Notes are channel posts by the coordinator ([`post_note`]), which wake
//! no model.

use crate::event_loop::channels::post_note;
use crate::event_loop::subagents::AgentHub;
use crate::local_git::state::short;
use crate::local_git::sync::commits;
use crate::local_git::{Moved, Recovered, Swept, SyncKind, SyncState};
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

/// `reason` up to its first number, so a count going up (and the words
/// that agree with it: `1 commit is`, `2 commits are`) is not news.
fn gist(reason: Option<&str>) -> String {
    let reason = reason.unwrap_or_default();
    let end = reason
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(reason.len());
    reason[..end].to_string()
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
            "Local git: {target} fast-forwarded to {} ({} from origin) in {}.",
            short(&moved.to),
            commits(moved.commits),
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

/// The note a recovery of a diverged target makes: where its local
/// commits went, and what lands them.
pub(crate) fn recovered_note(after: &SyncState, recovered: &Recovered) -> String {
    let target = &after.target;
    let branch = &recovered.branch;
    format!(
        "Local git: {target} had {} not on origin while origin moved on. They are kept on \
         {branch}, and {target} follows origin again at {} in {}. To land them, merge \
         origin/{target} into {branch} and ship it through the merge queue.",
        commits(recovered.commits),
        after.local.as_deref().map_or("?", short),
        after.checkout.display()
    )
}

/// The note a sweep makes; `None` when it deleted nothing.
pub(crate) fn swept_note(swept: &Swept) -> Option<String> {
    if swept.deleted.is_empty() {
        return None;
    }
    Some(format!(
        "Local git: deleted {} that held no work of their own (each with its commit in \
         aura.log).",
        match swept.deleted.len() {
            1 => "1 member branch".to_string(),
            count => format!("{count} member branches"),
        }
    ))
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
            note.contains("fast-forwarded to abcdef01 (2 commits from origin)"),
            "{note}"
        );
        assert_eq!(note_for(&in_sync, &in_sync, None), None);

        let blocked = state(SyncKind::Blocked, Some("has 1 commit"));
        let note = note_for(&in_sync, &blocked, None).unwrap();
        assert!(note.contains("blocked: has 1 commit"), "{note}");
        let more = state(SyncKind::Blocked, Some("has 2 commits"));
        assert_eq!(note_for(&blocked, &more, None), None, "a count is no news");
        let other = state(SyncKind::Blocked, Some("a merge is under way"));
        assert!(note_for(&blocked, &other, None).is_some());

        let note = note_for(&blocked, &in_sync, None).unwrap();
        assert!(note.contains("back in sync"), "{note}");
        let starting = state(SyncKind::Starting, None);
        assert_eq!(note_for(&starting, &in_sync, None), None);
    }

    #[test]
    fn a_recovery_names_the_branch_and_a_sweep_counts_what_went() {
        let recovered = Recovered {
            branch: "aura/recovered-main-6d228f69".to_string(),
            commits: 3,
        };
        let note = recovered_note(&state(SyncKind::InSync, None), &recovered);
        assert!(note.contains("main had 3 commits not on origin"), "{note}");
        assert!(
            note.contains("kept on aura/recovered-main-6d228f69"),
            "{note}"
        );
        assert!(note.contains("merge origin/main into"), "{note}");

        assert_eq!(swept_note(&Swept::default()), None);
        let swept = Swept {
            deleted: vec![("aura/agent-0123abcd".to_string(), "f00".to_string())],
            holding_work: Vec::new(),
        };
        assert!(swept_note(&swept)
            .unwrap()
            .contains("deleted 1 member branch"));
    }
}
