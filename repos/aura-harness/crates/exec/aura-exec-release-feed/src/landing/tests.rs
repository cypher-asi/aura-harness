use super::*;
use aura_exec_merge_queue::{EntryId, Origin, PrRef};
use chrono::{TimeZone, Utc};

fn entry(status: MergeStatus, merged: Option<&str>) -> MergeEntry {
    let json = serde_json::json!({
        "id": "q1238",
        "branch": "aura/workflow-edge-rus539",
        "head": "0c979be7",
        "status": "queued",
        "enqueued_at": "2026-12-06T02:00:00Z",
    });
    let mut entry: MergeEntry = serde_json::from_value(json).unwrap();
    entry.id = EntryId::new("q1238");
    entry.status = status;
    entry.merged = merged.map(str::to_string);
    entry.finished_at = Some(Utc.timestamp_millis_opt(1_765_000_000_000).unwrap());
    entry.pr = Some(PrRef {
        node_id: None,
        number: 812,
        url: "https://github.com/o/r/pull/812".to_string(),
    });
    entry.origin = Origin {
        agent_name: Some("RUS539".to_string()),
        ..Origin::default()
    };
    entry
}

#[test]
fn a_merged_entry_is_a_landing_with_its_pr_branch_author_and_entry() {
    let landing = Landing::from_entry(&entry(MergeStatus::Merged, Some("8f25f766"))).unwrap();
    assert_eq!(landing.commit, "8f25f766");
    assert_eq!(landing.landed_ms, 1_765_000_000_000);
    assert_eq!(landing.pr, Some(812));
    assert_eq!(landing.branch.as_deref(), Some("aura/workflow-edge-rus539"));
    assert_eq!(landing.author.as_deref(), Some("RUS539"));
    assert_eq!(landing.entry.as_deref(), Some("q1238"));
}

#[test]
fn a_failed_entry_or_one_without_a_merge_commit_is_no_landing() {
    assert!(Landing::from_entry(&entry(MergeStatus::Failed, Some("8f25f766"))).is_none());
    assert!(Landing::from_entry(&entry(MergeStatus::Merged, None)).is_none());
}

#[test]
fn history_commits_name_their_entry_or_pr_and_sync_merges_are_skipped() {
    let queue = Landing::from_history(
        "aaaa",
        5,
        "Merge aura/chat-footer-rus547 (q1237) through the merge queue",
        "\nAura-Queue-Entry: q1237 aura/chat-footer-rus547 834a56c3\n",
    )
    .unwrap();
    assert_eq!(queue.entry.as_deref(), Some("q1237"));
    assert_eq!(queue.branch.as_deref(), Some("aura/chat-footer-rus547"));
    assert_eq!(queue.author.as_deref(), Some("RUS547"));
    assert_eq!(queue.pr, None);

    let pr = Landing::from_history(
        "bbbb",
        5,
        "Merge pull request #163 from cypher-asi/aura/channels-rus12",
        "",
    )
    .unwrap();
    assert_eq!(pr.pr, Some(163));
    assert_eq!(pr.branch.as_deref(), Some("aura/channels-rus12"));
    assert_eq!(pr.author.as_deref(), Some("RUS12"));

    let direct = Landing::from_history("cccc", 5, "fix: prevent loop stall", "").unwrap();
    assert_eq!((direct.branch, direct.pr, direct.entry), (None, None, None));

    for sync in [
        "Merge branch 'main' of https://github.com/cypher-asi/aura-harness into x",
        "Merge remote-tracking branch 'origin/main' into aura/x-rus1",
        "Merge origin/main into land-buttery",
    ] {
        assert!(
            Landing::from_history("dddd", 5, sync, "").is_none(),
            "{sync}"
        );
    }
}

#[test]
fn the_author_is_the_code_a_branch_ends_in() {
    let cases = [
        ("aura/fix-scroll-rus12", Some("RUS12")),
        ("aura/zui-batch-9-popups-cards-rus512", Some("RUS512")),
        ("aura/edge-hit-area-2-rus539", Some("RUS539")),
        ("main", None),
        ("channels-merge", None),
        ("aura/rus12", None),
        ("feature-v2", None),
    ];
    for (branch, code) in cases {
        assert_eq!(author_of(branch).as_deref(), code, "{branch}");
    }
}
