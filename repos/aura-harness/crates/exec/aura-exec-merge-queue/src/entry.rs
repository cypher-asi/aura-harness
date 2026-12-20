//! What the queue holds: one [`MergeEntry`] per push, and the
//! [`QueuedPush`] marker a push tool's result carries so the hub knows a
//! push happened.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Key of the push marker in a push tool's JSON result.
pub const MERGE_QUEUE_KEY: &str = "merge_queue";

/// Identifier of a queue entry, unique within its repo's queue (`q17`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EntryId(String);

impl EntryId {
    /// The id of the `seq`th entry a queue ever took.
    #[must_use]
    pub fn from_seq(seq: u64) -> Self {
        Self(format!("q{seq}"))
    }

    /// An id as given (by a person or a tool), trimmed.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into().trim().to_string())
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The sequence number of an id the queue gave (`q17` is 17); `None`
    /// for one given by hand in another shape.
    #[must_use]
    pub fn seq(&self) -> Option<u64> {
        self.0.strip_prefix('q')?.parse().ok()
    }
}

/// The highest sequence number anywhere in `text`, read as a queue file
/// that no longer parses: every quoted `qN` id and `next_seq` (less one,
/// since it is the next id). 0 when there is none. Reading too high
/// only leaves a gap in the ids; too low would give one twice.
pub(crate) fn highest_seq_in(text: &str) -> u64 {
    let ids = text
        .split('"')
        .filter_map(|part| part.strip_prefix('q')?.parse::<u64>().ok());
    let next = text.split("\"next_seq\"").skip(1).filter_map(|rest| {
        let digits: String = rest
            .trim_start_matches(|c: char| c == ':' || c.is_whitespace())
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits
            .parse::<u64>()
            .ok()
            .map(|next| next.saturating_sub(1))
    });
    ids.chain(next).max().unwrap_or(0)
}

impl std::fmt::Display for EntryId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where an entry is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeStatus {
    /// Waiting for its turn.
    Queued,
    /// Being rebased, checked and landed. At most one entry per queue.
    Running,
    /// On the target branch.
    Merged,
    /// Not merged; `detail` says why.
    Failed,
}

impl MergeStatus {
    /// Whether the entry is done, merged or not.
    #[must_use]
    pub const fn is_finished(self) -> bool {
        matches!(self, Self::Merged | Self::Failed)
    }

    /// Lower-case name, as the Queue tab shows it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Merged => "merged",
            Self::Failed => "failed",
        }
    }
}

/// A push as its tool reported it: the branch it updated and the commit
/// it left there. `remote` is `None` for a local branch of a repo with no
/// remote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedPush {
    /// Branch the push updated
    pub branch: String,
    /// Commit the branch points at after the push
    pub head: String,
    /// Remote pushed to; `None` when the branch is only local
    #[serde(default)]
    pub remote: Option<String>,
}

impl QueuedPush {
    /// The push marker in a tool's text result, if it has one: the result
    /// is a JSON object with a [`MERGE_QUEUE_KEY`] object in it.
    #[must_use]
    pub fn from_tool_output(output: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(output.trim()).ok()?;
        let marker = value.get(MERGE_QUEUE_KEY)?.clone();
        let push: Self = serde_json::from_value(marker).ok()?;
        (!push.branch.is_empty() && !push.head.is_empty()).then_some(push)
    }

    /// The push in a result of a push tool from before the merge queue
    /// (`{"pushed": true, "branch", "commits": [{"sha"}, ...]}`, newest
    /// commit first), which carries no marker. A cloud machine pushes to
    /// its `origin`, the project's repository, so that is the remote.
    /// A marked result, an explicit queue opt-out (`queued: false`), or a
    /// push that sent no commits is not a legacy submission.
    #[must_use]
    pub fn from_legacy_output(output: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(output.trim()).ok()?;
        if value.get(MERGE_QUEUE_KEY).is_some()
            || value.get("queued").and_then(serde_json::Value::as_bool) == Some(false)
            || value.get("pushed")? != &serde_json::Value::Bool(true)
        {
            return None;
        }
        let branch = value.get("branch")?.as_str()?.trim();
        let head = value
            .get("commits")?
            .as_array()?
            .first()?
            .get("sha")?
            .as_str()?
            .trim();
        (!branch.is_empty() && !head.is_empty()).then(|| Self {
            branch: branch.to_string(),
            head: head.to_string(),
            remote: Some("origin".to_string()),
        })
    }

    /// The marker as the JSON value a push tool puts under
    /// [`MERGE_QUEUE_KEY`].
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "branch": self.branch,
            "head": self.head,
            "remote": self.remote,
        })
    }
}

/// Who asked for a merge, and from where.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    /// Hex id of the agent that pushed
    #[serde(default)]
    pub agent: Option<String>,
    /// The agent's name or code, for the Queue tab
    #[serde(default)]
    pub agent_name: Option<String>,
    /// Channel the agent works in
    #[serde(default)]
    pub channel: Option<String>,
    /// Queued by the scan of the forge's open PRs ([`crate::scan`]), not
    /// by the agent's own push: the Queue tab marks it "found on GitHub"
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub found_on_github: bool,
    /// The todos of other agents' lists the push delivers: those the
    /// requests its agent was working on when it pushed were for
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub todos: Vec<LinkedTodo>,
    /// Where the agent ran when it shipped the push, as its own ship
    /// recorded it; `None` for a push found on the remote, and in entries
    /// from before it was recorded
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shipped_from: Option<crate::ShippedFrom>,
}

/// A todo on an agent's list that a push delivers: the work an agent
/// was handed for it, which it pushed this for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedTodo {
    /// Hex id of the agent whose list it is on: the one that handed the
    /// work out
    pub list: String,
    /// Its id on that list
    pub id: String,
    /// What it asked, as the work was handed out
    #[serde(default)]
    pub text: String,
}

/// A request to merge a push.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeRequest {
    /// The push to merge
    pub push: QueuedPush,
    /// Who pushed it
    pub origin: Origin,
}

/// One merge in a repo's queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeEntry {
    /// The entry's id in its queue
    pub id: EntryId,
    /// Branch to merge
    pub branch: String,
    /// Commit of `branch` to merge
    pub head: String,
    /// Remote `branch` was pushed to; `None` for a local branch
    #[serde(default)]
    pub remote: Option<String>,
    /// Who pushed it
    #[serde(default)]
    pub origin: Origin,
    /// Where the entry is in its life
    pub status: MergeStatus,
    /// When it was queued (a re-push of a queued branch keeps its place)
    pub enqueued_at: DateTime<Utc>,
    /// When its branch was last pushed, when after `enqueued_at`
    #[serde(default)]
    pub pushed_at: Option<DateTime<Utc>>,
    /// When it last started running
    #[serde(default)]
    pub started_at: Option<DateTime<Utc>>,
    /// When it was merged or failed
    #[serde(default)]
    pub finished_at: Option<DateTime<Utc>>,
    /// When anything about it last changed: queued, pushed again,
    /// started, put back after a crash or finished. Waiting is measured
    /// from here ([`crate::QueueState::expire`]); none in files from
    /// before it was kept
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
    /// How many times it started running
    #[serde(default)]
    pub attempts: u32,
    /// What happened: the failure's reason, or how it merged
    #[serde(default)]
    pub detail: Option<String>,
    /// Commit the target branch points at after the merge
    #[serde(default)]
    pub merged: Option<String>,
    /// Files the entry changes against the target, recorded when it was
    /// queued ([`crate::overlap`]); empty until then
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// The commits the branch brings, recorded when it was queued
    /// ([`crate::commits`]); empty until then
    #[serde(default, skip_serializing_if = "crate::commits::CommitLog::is_empty")]
    pub commits: crate::commits::CommitLog,
    /// GitHub's immutable node ID for `head`, when verified at intake.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_node: Option<String>,
    /// The PR it lands through, once the queue found or opened it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<crate::report::PrRef>,
    /// Why it failed, in detail: the files or tests and their output
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<crate::report::Failure>,
    /// The target's tip it waits to move from: its tests failed on the
    /// target too ([`crate::HoldKind::TargetBroken`])
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parked_at: Option<String>,
    /// A later entry of the same branch that replaced this one: it merged
    /// after this one failed ([`crate::QueueState::finish`]), or it is a
    /// newer push of the branch that waited beside it
    /// ([`crate::QueueState::mirror`]). The failure is history, not
    /// something to fix; the entry stays `Failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<EntryId>,
    /// Who tests or tested it, when another queue does: the lease owner
    /// of the cloud runner (`runner:<machine>`) whose run this queue
    /// mirrors ([`crate::QueueState::mirror`]), kept once that run
    /// finished there. A running entry without it runs in this queue's
    /// own processor; a run started here clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tested_by: Option<String>,
    /// When each step of its last run started and ended
    /// ([`crate::live`]): saved when it finishes, shown while it runs,
    /// and what later runs' estimates are made of ([`crate::estimate`])
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<crate::live::StageMark>,
    /// Where it is in the queue's tree, while a tree holds it
    /// ([`crate::tree::place`]): for views only, never read back by the
    /// queue. An entry a newer queue placed somewhere this one can't read
    /// reads as unplaced.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::tree::place::lenient"
    )]
    pub place: Option<crate::tree::TreePlace>,
}

impl MergeEntry {
    /// Whether it failed and nothing of its branch merged since: a
    /// failure its agent still has to fix.
    #[must_use]
    pub fn is_open_failure(&self) -> bool {
        self.status == MergeStatus::Failed && self.superseded_by.is_none()
    }
}

impl MergeEntry {
    /// When its wait started: its last change, else its last push, else
    /// when it was queued.
    #[must_use]
    pub fn waiting_since(&self) -> DateTime<Utc> {
        self.updated_at
            .or(self.pushed_at)
            .unwrap_or(self.enqueued_at)
    }

    /// When it last changed: its last update, else when it finished,
    /// else when it started, else when it was queued. The coordinator's
    /// `queue_status` lists entries by it, newest first, so an old entry
    /// the cloud runner just started or landed comes first there; the
    /// QUEUE tab lists by when each was queued instead, so its order
    /// stays put.
    #[must_use]
    pub fn changed_at(&self) -> DateTime<Utc> {
        self.updated_at
            .or(self.finished_at)
            .or(self.started_at)
            .unwrap_or(self.enqueued_at)
    }

    /// Short form of `head`, for messages.
    #[must_use]
    pub fn short_head(&self) -> &str {
        short_sha(&self.head)
    }
}

/// The first 8 characters of `sha` (all of it when shorter).
#[must_use]
pub fn short_sha(sha: &str) -> &str {
    sha.get(..8).unwrap_or(sha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_read_their_sequence_numbers() {
        assert_eq!(EntryId::from_seq(17).seq(), Some(17));
        assert_eq!(EntryId::new("by-hand").seq(), None);
        let cases = [
            ("", 0),
            ("{ half a", 0),
            (r#"{"next_seq":12,"entries":[{"id":"q4"#, 11),
            (
                r#"{"next_seq": 3, "entries":[{"id":"q9","superseded_by":"q10"}"#,
                10,
            ),
            (r#"{"entries":[{"id":"q7","branch":"aura/q99x"}]"#, 7),
        ];
        for (text, highest) in cases {
            assert_eq!(highest_seq_in(text), highest, "{text}");
        }
    }
    #[test]
    fn marker_round_trips_through_a_tool_result() {
        let push = QueuedPush {
            branch: "aura/fix-1".to_string(),
            head: "abc123".to_string(),
            remote: Some("origin".to_string()),
        };
        let output = serde_json::json!({ "pushed": true, MERGE_QUEUE_KEY: push.to_json() });
        assert_eq!(
            QueuedPush::from_tool_output(&output.to_string()),
            Some(push)
        );
    }

    #[test]
    fn results_without_a_marker_are_not_pushes() {
        for output in [
            "",
            "not json",
            r#"{"pushed":true}"#,
            r#"{"merge_queue":{"branch":"","head":"x"}}"#,
            r#"{"merge_queue":"text"}"#,
        ] {
            assert_eq!(QueuedPush::from_tool_output(output), None, "{output}");
        }
    }

    #[test]
    fn a_push_from_before_the_queue_is_read_without_a_marker() {
        let old = r#"{"pushed":true,"remote":"https://***@github.com/acme/app.git","branch":"aura/re-re36",
            "commits":[{"sha":"bbb222","message":"second"},{"sha":"aaa111","message":"first"}]}"#;
        assert_eq!(QueuedPush::from_tool_output(old), None, "no marker");
        assert_eq!(
            QueuedPush::from_legacy_output(old),
            Some(QueuedPush {
                branch: "aura/re-re36".to_string(),
                head: "bbb222".to_string(),
                remote: Some("origin".to_string()),
            })
        );
        for not_one in [
            r#"{"pushed":true,"branch":"b","commits":[]}"#,
            r#"{"pushed":false,"branch":"b","commits":[{"sha":"x"}]}"#,
            r#"{"pushed":true,"branch":"b","commits":[{"sha":"x"}],"merge_queue":{"branch":"b","head":"x"}}"#,
            "not json",
        ] {
            assert_eq!(QueuedPush::from_legacy_output(not_one), None, "{not_one}");
        }
    }

    #[test]
    fn entry_round_trips_through_json() {
        let entry = MergeEntry {
            id: EntryId::from_seq(3),
            branch: "aura/x".to_string(),
            head: "0123456789abcdef".to_string(),
            remote: None,
            origin: Origin::default(),
            status: MergeStatus::Failed,
            enqueued_at: DateTime::from_timestamp(1_700_000_000, 0).unwrap_or_default(),
            pushed_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            attempts: 2,
            detail: Some("tests failed".to_string()),
            merged: None,
            files: vec!["src/a.rs".to_string()],
            commits: crate::commits::CommitLog::default(),
            commit_node: Some("C_head".into()),
            pr: Some(crate::report::PrRef {
                node_id: Some("PR_recorded".into()),
                number: 12,
                url: "https://github.com/o/r/pull/12".to_string(),
            }),
            failure: Some(crate::report::Failure {
                kind: crate::report::FailureKind::Check,
                reason: "tests failed".to_string(),
                tests: vec!["cli_golden_top_level_help".to_string()],
                excerpt: Some("-old\n+new".to_string()),
                ..crate::report::Failure::default()
            }),
            parked_at: Some("feedc0de".to_string()),
            superseded_by: Some(EntryId::from_seq(9)),
            tested_by: Some("runner:m1".to_string()),
            stages: Vec::new(),
            place: None,
        };
        let json = serde_json::to_string(&entry).unwrap();
        assert_eq!(serde_json::from_str::<MergeEntry>(&json).unwrap(), entry);
        let mut old = serde_json::to_value(&entry).unwrap();
        old.as_object_mut().unwrap().remove("commit_node");
        old["pr"].as_object_mut().unwrap().remove("node_id");
        let old: MergeEntry = serde_json::from_value(old).unwrap();
        assert_eq!(old.commit_node, None);
        assert_eq!(old.pr.unwrap().node_id, None);
        assert_eq!(entry.short_head(), "01234567");
    }
}
