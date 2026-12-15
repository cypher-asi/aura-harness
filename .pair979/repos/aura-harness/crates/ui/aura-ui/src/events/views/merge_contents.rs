//! What a merge carries, as its hover card shows it: the commits its
//! branch brings and the todos it delivers. Both are recorded by the hub
//! once, when the push is queued, and sent with the queue's view, so the
//! card reads them without asking for anything.

use super::hud::TodoProof;
use super::merge_queue::MergeEntryView;
use serde::{Deserialize, Serialize};

/// A commit a merge's branch brings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryCommitView {
    /// Its short sha
    pub sha: String,
    /// Its subject line
    pub subject: String,
}

/// A todo on an agent's list that a merge delivers: the work its agent
/// was handed for that todo, which it pushed the merge for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryTodoView {
    /// Hex id of the agent whose list it is on: the one that handed the
    /// work out
    pub list: String,
    /// Its id on that list
    pub id: String,
    /// What it asked, as the work was handed out
    #[serde(default)]
    pub text: String,
}

impl MergeEntryView {
    /// Whether a todo proved by `proof` is delivered by this merge:
    /// shipped with its branch, or landed as its merge commit.
    #[must_use]
    pub fn delivers(&self, proof: &TodoProof) -> bool {
        if proof.names(&self.branch) {
            return true;
        }
        let landed = self
            .merged
            .as_deref()
            .map(str::trim)
            .filter(|sha| !sha.is_empty());
        matches!((proof, landed), (TodoProof::Landed { merge: full }, Some(sha)) if full.starts_with(sha))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> MergeEntryView {
        MergeEntryView {
            branch: "aura/card".into(),
            merged: Some("c9827ec7".into()),
            ..MergeEntryView::default()
        }
    }

    #[test]
    fn a_todo_shipped_with_the_branch_or_landed_as_its_merge_is_delivered() {
        let entry = entry();
        let shipped = TodoProof::Shipped {
            branches: vec!["aura/card".into()],
        };
        let landed = TodoProof::Landed {
            merge: "c9827ec71c38e8bf".into(),
        };
        assert!(entry.delivers(&shipped));
        assert!(entry.delivers(&landed));
        let other = TodoProof::Shipped {
            branches: vec!["aura/other".into()],
        };
        assert!(!entry.delivers(&other));
        assert!(!entry.delivers(&TodoProof::Marked));
        let unlanded = MergeEntryView {
            merged: None,
            ..entry
        };
        assert!(!unlanded.delivers(&landed));
    }

    #[test]
    fn a_view_without_commits_or_todos_still_reads() {
        let old = r#"{"id":"q1","branch":"aura/x","head":"abc","state":"merged",
            "queued_at":"2026-12-03T23:00:00Z"}"#;
        let mut entry: MergeEntryView = serde_json::from_str(old).unwrap();
        assert!(entry.commits.is_empty() && entry.todos.is_empty());
        assert_eq!(entry.commit_count, 0);
        entry.commits.push(EntryCommitView {
            sha: "01234567".into(),
            subject: "Draw the card".into(),
        });
        entry.commit_count = 3;
        entry.todos.push(EntryTodoView {
            list: "co".into(),
            id: "t1".into(),
            text: "Hover card".into(),
        });
        let sent = serde_json::to_string(&entry).unwrap();
        let back: MergeEntryView = serde_json::from_str(&sent).unwrap();
        assert_eq!(back, entry);
    }
}
