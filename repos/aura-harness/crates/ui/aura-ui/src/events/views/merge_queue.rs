//! A channel's merge queue, as its QUEUE tab shows it.

use serde::{Deserialize, Serialize};

/// Where a merge is in its life.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeStateView {
    /// Waiting for its turn
    #[default]
    Queued,
    /// Being rebased, checked and landed
    Running,
    /// On the target branch
    Merged,
    /// Not merged; the entry's detail says why
    Failed,
    /// Failed, but a later push of the same branch merged since: history,
    /// nothing to fix
    Superseded,
}

impl MergeStateView {
    /// Upper-case name, as the QUEUE tab shows it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Queued => "QUEUED",
            Self::Running => "RUNNING",
            Self::Merged => "MERGED",
            Self::Failed => "FAILED",
            Self::Superseded => "SUPERSEDED",
        }
    }
}

/// One merge in a repo's queue.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeEntryView {
    /// Entry id in its queue (`q17`)
    pub id: String,
    /// Branch it merges
    pub branch: String,
    /// Short sha of the pushed commit
    pub head: String,
    /// Agent that pushed it: its code or name, when known
    #[serde(default)]
    pub agent: Option<String>,
    /// Where it is in its life
    pub state: MergeStateView,
    /// When it was queued, RFC 3339
    pub queued_at: String,
    /// When it last started running, RFC 3339: what a running entry's
    /// time counts from. `None` until it first runs, and in views from
    /// before it was sent
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    /// When it was merged or failed, RFC 3339
    #[serde(default)]
    pub finished_at: Option<String>,
    /// When it last changed, RFC 3339; `None` in views from before it was
    /// sent. QUEUE orders and groups by `queued_at` instead, so its list
    /// stays put as entries change
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_at: Option<String>,
    /// How many times it started running
    #[serde(default)]
    pub attempts: u32,
    /// What happened: why it failed, or how it merged
    #[serde(default)]
    pub detail: Option<String>,
    /// Short sha the target branch moved to
    #[serde(default)]
    pub merged: Option<String>,
    /// Other work in flight that changes the same files, one line each:
    /// `q12 aura/x (RUS1): src/a.rs, src/b.rs`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlaps: Vec<String>,
    /// The tests that failed it, shown first
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failing_tests: Vec<String>,
    /// What the failure printed: a test's assertion or snapshot diff, or
    /// the conflicting files
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_excerpt: Option<String>,
    /// The PR it lands through
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<String>,
    /// Waiting behind a broken target, until it moves or is let run
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parked: bool,
    /// Queued by the hub's scan of GitHub's open PRs, not by the agent's
    /// own push
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub found_on_github: bool,
    /// What it waits for, in a sentence, while it waits or runs: `waits
    /// behind q16`, `being built and tested on the cloud runner`. `None`
    /// once it finished, and in views from before it was sent
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<String>,
    /// Where it is or was tested: the cloud runner's machine, or `this
    /// computer`; `None` before it first runs
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tested_on: Option<String>,
    /// The channel of the agent that pushed it, when known: a queue's
    /// view goes to every channel on its repo, each showing its own
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// Where the queue's tree of checks has it, while it waits or runs
    /// in one; `None` out of a tree, and in views from before it was sent
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<TreePlaceView>,
    /// The newest commits its branch brings, newest first, as recorded
    /// when it was queued; empty before that and in older views
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commits: Vec<super::merge_contents::EntryCommitView>,
    /// How many commits its branch brings in all, those not in
    /// [`Self::commits`] too; 0 when not known
    #[serde(default, skip_serializing_if = "is_zero")]
    pub commit_count: usize,
    /// The todos on other agents' lists it delivers, as its push linked
    /// them
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub todos: Vec<super::merge_contents::EntryTodoView>,
}

/// Where a tree of checks has an entry: the leaf that holds it, and how
/// far it got there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TreePlaceView {
    /// The leaf that holds it, counted from 0; `None` when it runs alone
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf: Option<usize>,
    /// How far it got
    pub at: TreeAtView,
}

/// How far an entry got in a tree of checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TreeAtView {
    /// Held by its leaf, not checked yet
    Waiting,
    /// Its leaf is checking it
    Checking,
    /// Its leaf failed, and halves it to find which entry broke it
    Narrowing,
    /// Its leaf passed; it waits for the root
    Passed,
    /// The root checks it with the other leaves' entries, then lands it
    Root,
    /// It runs alone, out of the tree
    Alone,
}

impl TreeAtView {
    /// One lower-case word, as the SWARM graph shows it.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Checking => "checking",
            Self::Narrowing => "narrowing",
            Self::Passed => "passed",
            Self::Root => "at the root",
            Self::Alone => "alone",
        }
    }
}

/// A repo's merge queue.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeQueueView {
    /// Branch merges land on
    pub target: String,
    /// Folder of the repo
    pub repo: String,
    /// The entries shown, newest first: every waiting and running one,
    /// and the newest finished ones
    pub entries: Vec<MergeEntryView>,
    /// Finished merges older than those shown, which
    /// `UiEvent::LoadOlderMerges` asks for a page at a time
    #[serde(default)]
    pub older: u64,
    /// Why the target is broken, when the queue found it failing its own
    /// checks: shown above every entry
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub broken: Option<String>,
    /// Who held the queue by hand, and why, while it is held
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<String>,
    /// The last clear of the finished history by hand, when there was one
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleared: Option<HistoryClearedView>,
    /// The repo's page on github.com (`https://github.com/owner/repo`),
    /// when its remote is there: QUEUE links each branch under it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<String>,
    /// Where the queue's merges are tested and land, or why they wait,
    /// when its cloud runner lands them (one sentence)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner: Option<String>,
    /// Every waiting and running entry, followed live: its steps, its
    /// feed and how far along it is; the running ones first, then the
    /// line in the order the queue runs it, each with its place, then
    /// those out of the line (parked, or waiting out their failures)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub live: Vec<super::merge_live::MergeLiveView>,
    /// When the cloud runner last answered a poll, Unix seconds
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner_heard: Option<i64>,
    /// How many leaves the queue's tree of checks has: 0 or 1 when it
    /// checks one run at a time, and in views from before it was sent
    #[serde(default, skip_serializing_if = "is_zero")]
    pub leaves: usize,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl MergeEntryView {
    /// When it last changed, RFC 3339: [`Self::changed_at`], else, in a
    /// view from before that was sent, when it was queued.
    #[must_use]
    pub fn changed(&self) -> &str {
        self.changed_at.as_deref().unwrap_or(&self.queued_at)
    }
}

impl MergeQueueView {
    /// The entries under test now, oldest started first.
    #[must_use]
    pub fn running(&self) -> Vec<&MergeEntryView> {
        let mut running: Vec<&MergeEntryView> = self
            .entries
            .iter()
            .filter(|entry| entry.state == MergeStateView::Running)
            .collect();
        running.sort_by(|a, b| a.started_at.cmp(&b.started_at));
        running
    }

    /// Entry `id` followed live, while it waits or runs.
    #[must_use]
    pub fn live_of(&self, id: &str) -> Option<&super::merge_live::MergeLiveView> {
        self.live.iter().find(|live| live.id == id)
    }

    /// Whether the queue has finished merges to clear: shown or older.
    #[must_use]
    pub fn has_history(&self) -> bool {
        self.older > 0
            || self.entries.iter().any(|entry| {
                !matches!(
                    entry.state,
                    MergeStateView::Queued | MergeStateView::Running
                )
            })
    }

    /// The page `entry`'s external-link arrow opens: its PR, else its
    /// branch on GitHub ([`Self::branch_url`]); `None` with neither.
    #[must_use]
    pub fn entry_page(&self, entry: &MergeEntryView) -> Option<String> {
        let pr = entry
            .pr
            .as_deref()
            .map(str::trim)
            .filter(|pr| !pr.is_empty());
        pr.map(str::to_string)
            .or_else(|| self.branch_url(&entry.branch))
    }

    /// The page of `branch` on github.com, under [`Self::web`]: `None`
    /// without a repo page, for an empty branch, or for one with a part
    /// that is no plain path segment.
    #[must_use]
    pub fn branch_url(&self, branch: &str) -> Option<String> {
        let web = self.web.as_deref()?.trim_end_matches('/');
        if !web.starts_with("https://github.com/") || branch.trim().is_empty() {
            return None;
        }
        let mut path = String::new();
        for segment in branch.trim().split('/') {
            if segment.is_empty() || segment == "." || segment == ".." {
                return None;
            }
            path.push('/');
            path.push_str(&encode_segment(segment));
        }
        Some(format!("{web}/tree{path}"))
    }
}

/// The number of a PR's address: `424` for `.../pull/424`.
#[must_use]
pub fn pr_number(url: &str) -> Option<&str> {
    url.trim()
        .trim_end_matches('/')
        .rsplit_once("/pull/")
        .map(|(_, number)| number)
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A clear of a queue's finished history by hand: the queue keeps every
/// merge on disk and shows those that finished since.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryClearedView {
    /// Who cleared it
    pub by: String,
    /// When, RFC 3339
    pub at: String,
    /// How many finished merges it cleared from view
    pub merges: u64,
}

/// `segment` with every byte but an unreserved one percent-encoded.
fn encode_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The link a QUEUE action reads as: `aura-queue:<action>[:<entry id>]`.
#[must_use]
pub fn queue_action_url(action: &str, id: Option<&str>) -> String {
    match id {
        Some(id) => format!("{QUEUE_ACTION_SCHEME}{action}:{id}"),
        None => format!("{QUEUE_ACTION_SCHEME}{action}"),
    }
}

/// The action and entry id a QUEUE action link names, when `url` is one.
#[must_use]
pub fn parse_queue_action(url: &str) -> Option<(String, Option<String>)> {
    let rest = url.strip_prefix(QUEUE_ACTION_SCHEME)?;
    let mut parts = rest.splitn(2, ':');
    let action = parts.next().filter(|a| !a.is_empty())?.to_string();
    Some((action, parts.next().map(str::to_string)))
}

/// Links that are QUEUE actions, not pages, start with this.
pub const QUEUE_ACTION_SCHEME: &str = "aura-queue:";

/// Links that open a QUEUE entry's details in the app, not a page, start
/// with this, then the entry's id.
pub const ENTRY_DETAILS_SCHEME: &str = "aura-queue-entry:";

/// The link that opens entry `id`'s details.
#[must_use]
pub fn entry_details_url(id: &str) -> String {
    format!("{ENTRY_DETAILS_SCHEME}{id}")
}

/// The entry id a details link names, when `url` is one.
#[must_use]
pub fn parse_entry_details(url: &str) -> Option<&str> {
    url.strip_prefix(ENTRY_DETAILS_SCHEME)
        .filter(|id| !id.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(web: Option<&str>) -> MergeQueueView {
        MergeQueueView {
            web: web.map(str::to_string),
            ..MergeQueueView::default()
        }
    }

    #[test]
    fn an_entry_changed_when_it_says_else_when_it_was_queued() {
        let old = r#"{"id":"q1","branch":"aura/x","head":"abc","state":"merged",
            "queued_at":"2026-12-03T23:00:00Z"}"#;
        let mut entry: MergeEntryView = serde_json::from_str(old).unwrap();
        assert_eq!(
            entry.changed(),
            "2026-12-03T23:00:00Z",
            "a view from before"
        );
        entry.changed_at = Some("2026-12-04T00:39:11Z".to_string());
        assert_eq!(entry.changed(), "2026-12-04T00:39:11Z");
    }

    #[test]
    fn a_place_in_the_tree_is_sent_and_is_none_in_older_views() {
        let old = r#"{"id":"q1","branch":"aura/x","head":"abc","state":"running",
            "queued_at":"2026-12-03T23:00:00Z"}"#;
        let mut entry: MergeEntryView = serde_json::from_str(old).unwrap();
        assert_eq!(entry.place, None, "a view from before");
        entry.place = Some(TreePlaceView {
            leaf: Some(2),
            at: TreeAtView::Passed,
        });
        let sent = serde_json::to_string(&entry).unwrap();
        assert!(
            sent.contains(r#""place":{"leaf":2,"at":"passed"}"#),
            "{sent}"
        );
        let back: MergeEntryView = serde_json::from_str(&sent).unwrap();
        assert_eq!(back, entry);

        let queue: MergeQueueView =
            serde_json::from_str(r#"{"target":"main","repo":"/r","entries":[]}"#).unwrap();
        assert_eq!(queue.leaves, 0, "a view from before");
        assert!(!serde_json::to_string(&queue).unwrap().contains("leaves"));
    }

    #[test]
    fn a_branch_links_to_its_tree_on_github() {
        let queue = queue(Some("https://github.com/o/r"));
        assert_eq!(
            queue.branch_url("aura/x").as_deref(),
            Some("https://github.com/o/r/tree/aura/x")
        );
        assert_eq!(
            queue.branch_url("feat/a b#c").as_deref(),
            Some("https://github.com/o/r/tree/feat/a%20b%23c")
        );
    }

    #[test]
    fn no_link_without_a_github_page_or_a_plain_branch() {
        assert_eq!(queue(None).branch_url("aura/x"), None);
        let elsewhere = queue(Some("https://gitlab.com/o/r"));
        assert_eq!(elsewhere.branch_url("aura/x"), None);
        let github = queue(Some("https://github.com/o/r/"));
        for branch in ["", "a//b", "../x", "a/./b"] {
            assert_eq!(github.branch_url(branch), None, "{branch:?}");
        }
    }
}
