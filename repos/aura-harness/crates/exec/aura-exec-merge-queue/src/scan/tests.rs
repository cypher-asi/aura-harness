use super::*;
use crate::entry::{EntryId, MergeStatus};

fn pull(number: u64, branch: &str, head: &str) -> OpenPull {
    OpenPull {
        pr: PrRef {
            node_id: None,
            number,
            url: format!("https://github.com/o/r/pull/{number}"),
        },
        branch: branch.to_string(),
        head: head.to_string(),
        draft: false,
        fork: false,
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
        enqueued_at: chrono::Utc::now(),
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

/// Only `rus12` is a known agent.
fn owner(code: &str) -> Option<Origin> {
    (code == "rus12").then(|| Origin {
        agent: Some("ab".repeat(32)),
        agent_name: Some("RUS12".to_string()),
        channel: Some("c1".to_string()),
        found_on_github: false,
        todos: Vec::new(),
        shipped_from: None,
    })
}

/// No head is the queue's own commit.
fn none(_head: &str) -> bool {
    false
}

fn picked(scanned: &Scanned) -> Vec<u64> {
    scanned.queue.iter().map(|(pr, _)| pr.number).collect()
}

#[test]
fn a_branch_names_its_agent_code() {
    for (branch, code) in [
        ("aura/fix-scroll-rus12", Some("rus12")),
        ("aura/encrypt-local-database-rus205", Some("rus205")),
        ("aura/integrations-menu", None),
        ("aura/nodash", None),
        ("feature/x-rus1", None),
        ("aura/x-ru$1", None),
    ] {
        assert_eq!(code_of(branch), code, "{branch}");
    }
}

#[test]
fn an_unseen_pr_is_queued_as_its_agent_found_on_github() {
    let scanned = pick(
        &[pull(172, "aura/fix-rus12", "h1")],
        &[],
        "main",
        &owner,
        &none,
    );
    assert_eq!(picked(&scanned), [172]);
    let request = &scanned.queue[0].1;
    assert_eq!(request.push.head, "h1");
    assert_eq!(request.push.remote.as_deref(), Some("origin"));
    assert_eq!(request.origin.agent_name.as_deref(), Some("RUS12"));
    assert_eq!(request.origin.channel.as_deref(), Some("c1"));
    assert!(request.origin.found_on_github);
}

#[test]
fn a_head_in_the_queue_in_any_state_is_skipped_and_a_moved_one_is_not() {
    for status in [
        MergeStatus::Queued,
        MergeStatus::Running,
        MergeStatus::Merged,
        MergeStatus::Failed,
    ] {
        let entries = [entry("aura/fix-rus12", "h1", status)];
        let scanned = pick(
            &[pull(1, "aura/fix-rus12", "h1")],
            &entries,
            "main",
            &owner,
            &none,
        );
        assert!(scanned.queue.is_empty(), "{status:?}");
        assert_eq!(scanned.skipped[0].1, "its head is in the queue already");
        if status == MergeStatus::Running {
            continue;
        }
        let moved = pick(
            &[pull(1, "aura/fix-rus12", "h2")],
            &entries,
            "main",
            &owner,
            &none,
        );
        assert_eq!(picked(&moved), [1], "a moved head after {status:?}");
    }
}

#[test]
fn a_branch_with_an_entry_running_is_skipped_whatever_its_head() {
    let entries = [
        entry("aura/fix-rus12", "h1", MergeStatus::Running),
        entry("aura/other-rus12", "o1", MergeStatus::Running),
    ];
    // The queue's merge commit, pushed to the branch while it lands.
    let scanned = pick(
        &[pull(1, "aura/fix-rus12", "m1")],
        &entries,
        "main",
        &owner,
        &none,
    );
    assert!(scanned.queue.is_empty());
    assert_eq!(scanned.skipped[0].1, "its branch has an entry running");
    // Another branch's running entry doesn't stop this one.
    let queued = [entry("aura/fix-rus12", "h1", MergeStatus::Queued)];
    let moved = pick(
        &[pull(1, "aura/fix-rus12", "h2")],
        &queued,
        "main",
        &owner,
        &none,
    );
    assert_eq!(picked(&moved), [1]);
}

#[test]
fn a_head_the_queue_made_is_skipped() {
    let made = |head: &str| head == "m1";
    let entries = [entry("aura/fix-rus12", "h1", MergeStatus::Queued)];
    let pulls = [
        pull(1, "aura/fix-rus12", "m1"),
        pull(2, "aura/new-rus12", "n1"),
    ];
    let scanned = pick(&pulls, &entries, "main", &owner, &made);
    assert_eq!(picked(&scanned), [2]);
    assert_eq!(
        scanned.skipped[0].1,
        "its head is a commit the merge queue made"
    );
}

#[test]
fn drafts_forks_the_target_and_other_branches_are_skipped() {
    let mut draft = pull(1, "aura/a-rus12", "h");
    draft.draft = true;
    let mut fork = pull(2, "aura/b-rus12", "h");
    fork.fork = true;
    let pulls = [
        draft,
        fork,
        pull(3, "main", "h"),
        pull(4, "dependabot/cargo-x", "h"),
    ];
    let scanned = pick(&pulls, &[], "main", &owner, &none);
    assert!(scanned.queue.is_empty());
    let why: Vec<&str> = scanned
        .skipped
        .iter()
        .map(|(_, why)| why.as_str())
        .collect();
    assert_eq!(
        why,
        [
            "a draft",
            "from a fork",
            "its branch is the target",
            "dependabot/cargo-x is not an agent's branch"
        ]
    );
}

#[test]
fn an_unknown_owner_is_skipped_not_guessed() {
    let pulls = [
        pull(1, "aura/x-rus99", "h"),
        pull(2, "aura/integrations-menu", "h"),
    ];
    let scanned = pick(&pulls, &[], "main", &owner, &none);
    assert!(scanned.queue.is_empty());
    assert_eq!(scanned.skipped[0].1, "no agent has code rus99");
    assert_eq!(
        scanned.skipped[1].1,
        "aura/integrations-menu names no agent code"
    );
}
