#![allow(clippy::unwrap_used)]

use super::*;
use crate::entry::{EntryId, MergeStatus};
use chrono::Duration;

fn found(branch: &str, head: &str) -> BranchHead {
    BranchHead {
        branch: branch.to_string(),
        head: head.to_string(),
    }
}

fn entry(branch: &str, head: &str, status: MergeStatus) -> MergeEntry {
    MergeEntry {
        id: EntryId::from_seq(1),
        branch: branch.to_string(),
        head: head.to_string(),
        remote: Some("origin".to_string()),
        origin: Origin::default(),
        status,
        enqueued_at: Utc::now(),
        pushed_at: None,
        started_at: None,
        finished_at: None,
        updated_at: None,
        attempts: 0,
        detail: None,
        merged: None,
        files: Vec::new(),
        commits: crate::commits::CommitLog::default(),
        commit_node: None,
        pr: None,
        failure: None,
        parked_at: None,
        superseded_by: None,
        tested_by: None,
        stages: Vec::new(),
        place: None,
    }
}

/// Any code is an agent, as on the runner.
fn owner(code: &str) -> Option<Origin> {
    code.strip_prefix("rus").map(|_| Origin {
        agent_name: Some(code.to_ascii_uppercase()),
        ..Origin::default()
    })
}

/// The queue made `m1` only.
fn made(head: &str) -> bool {
    head == "m1"
}

#[test]
fn ls_remote_output_gives_the_agents_branches() {
    let listed = "\
a1b2\trefs/heads/aura/fix-rus1
c3d4\trefs/heads/main
e5f6\trefs/heads/aura/x-rus2
zz\trefs/heads/aura/bad-sha-rus3
0a0a\trefs/tags/aura/v1
";
    assert_eq!(
        parse_ls_remote(listed),
        [found("aura/fix-rus1", "a1b2"), found("aura/x-rus2", "e5f6")]
    );
    assert!(parse_ls_remote("").is_empty());
}

/// What becomes of a head: `None` queued, else why it is skipped and
/// whether a later look may queue it.
type Outcome = Option<(&'static str, bool)>;

/// Each branch and head, with the queue, the facts and the drafts of
/// [`picked`], and what becomes of it.
const CASES: [(&str, &str, Outcome); 12] = [
    ("aura/new-rus1", "n1", None),
    (
        "aura/queued-rus1",
        "q1",
        Some(("its head is in the queue already", false)),
    ),
    ("aura/queued-rus1", "q2", None),
    (
        "aura/landed-rus1",
        "l1",
        Some(("its head is in the queue already", false)),
    ),
    (
        "aura/running-rus1",
        "r2",
        Some(("its branch has an entry running", true)),
    ),
    (
        "aura/left-rus1",
        "m1",
        Some(("its head is a commit the merge queue made", false)),
    ),
    (
        "aura/on-main-rus1",
        "t1",
        Some(("main holds its head", false)),
    ),
    (
        "aura/old-rus1",
        "s1",
        Some(("its head was committed over 24 h ago", false)),
    ),
    (
        "aura/no-code",
        "c1",
        Some(("aura/no-code names no agent code", false)),
    ),
    ("aura/draft-rus1", "d1", Some(("its PR is a draft", true))),
    (
        "aura/unread-rus1",
        "u1",
        Some(("its commit couldn't be read", true)),
    ),
    ("main", "x1", Some(("its branch is the target", false))),
];

/// The facts of every head [`CASES`] reads, at `now`.
fn facts(now: DateTime<Utc>) -> HashMap<String, HeadFacts> {
    let fresh = HeadFacts {
        on_target: false,
        committed_at: now - Duration::hours(1),
    };
    let mut facts: HashMap<String, HeadFacts> = ["n1", "q2", "d1", "r2"]
        .into_iter()
        .map(|head| (head.to_string(), fresh))
        .collect();
    let on_main = HeadFacts {
        on_target: true,
        ..fresh
    };
    facts.insert("t1".to_string(), on_main);
    let stale = HeadFacts {
        on_target: false,
        committed_at: now - Duration::hours(30),
    };
    facts.insert("s1".to_string(), stale);
    facts
}

/// [`CASES`] picked against a queue with one waiting, one landed and one
/// running entry.
fn picked() -> Picked {
    let now = Utc::now();
    let entries = [
        entry("aura/queued-rus1", "q1", MergeStatus::Queued),
        entry("aura/landed-rus1", "l1", MergeStatus::Merged),
        entry("aura/running-rus1", "r1", MergeStatus::Running),
    ];
    let facts = facts(now);
    let drafts: HashSet<String> = ["aura/draft-rus1".to_string()].into();
    let heads: Vec<BranchHead> = CASES
        .iter()
        .map(|(branch, head, _)| found(branch, head))
        .collect();
    let screen_by = Screen {
        entries: &entries,
        target: "main",
        owner: &owner,
        made_by_queue: &made,
    };
    let judge_by = Judge {
        target: "main",
        drafts: &drafts,
        facts: &facts,
        now,
        fresh_for: Duration::hours(24),
    };
    pick_branches(&heads, &screen_by, &judge_by)
}

#[test]
fn each_rule_of_branch_intake() {
    let picked = picked();
    for (branch, head, expected) in CASES {
        let queued = picked
            .queue
            .iter()
            .any(|r| r.push.branch == branch && r.push.head == head);
        let skip = picked
            .skipped
            .iter()
            .find(|(f, _)| f.branch == branch && f.head == head)
            .map(|(_, skip)| (skip.why.as_str(), skip.again));
        match expected {
            None => assert!(queued && skip.is_none(), "{branch}@{head}: {skip:?}"),
            Some(expected) => {
                assert!(!queued, "{branch}@{head} queued");
                assert_eq!(skip, Some(expected), "{branch}@{head}");
            }
        }
    }
    let new = picked
        .queue
        .iter()
        .find(|r| r.push.branch == "aura/new-rus1")
        .unwrap();
    assert_eq!(new.origin.agent_name.as_deref(), Some("RUS1"));
    assert!(new.origin.found_on_github);
}
