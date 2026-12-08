#![allow(clippy::unwrap_used)]

use super::*;
use serde_json::{json, Value};

fn run(id: u64, suite: u64, status: &str, conclusion: Value, prs: Value) -> Value {
    json!({"id":id,"check_suite":{"id":suite},"name":"test","status":status,
        "conclusion":conclusion,"pull_requests":prs})
}

fn summary(runs: Value, statuses: Value) -> Result<RevisionChecks, ForgeError> {
    let mut result = RevisionChecks::Empty;
    collect(
        7,
        serde_json::from_value(runs).unwrap(),
        serde_json::from_value(statuses).unwrap(),
        &mut result,
    )?;
    Ok(result)
}

#[test]
fn latest_applicable_attempt_wins_but_not_over_an_independent_suite() {
    let old = run(1, 10, "completed", json!("failure"), json!([]));
    let new = run(2, 10, "in_progress", Value::Null, json!([{"number":7}]));
    let unrelated = run(3, 10, "completed", json!("success"), json!([{"number":8}]));
    assert_eq!(
        summary(json!([unrelated, new, old]), json!([])).unwrap(),
        RevisionChecks::Pending("test".into())
    );
    let other = run(4, 11, "completed", json!("skipped"), json!([]));
    assert_eq!(
        summary(json!([old, other]), json!([])).unwrap(),
        RevisionChecks::Failed("test: failure".into())
    );
}

#[test]
fn only_the_queue_status_is_exempt() {
    let own = json!({"context":"Aura/Merge-Queue","state":"pending"});
    assert_eq!(
        summary(json!([]), json!([own])).unwrap(),
        RevisionChecks::Empty
    );
    for conclusion in ["neutral", "success", "skipped"] {
        let check = run(1, 10, "completed", json!(conclusion), json!([]));
        assert_eq!(
            summary(json!([check]), json!([own])).unwrap(),
            RevisionChecks::Passed
        );
    }
    let external = json!({"context":"deploy","state":"error"});
    assert_eq!(
        summary(json!([]), json!([own, external])).unwrap(),
        RevisionChecks::Failed("deploy: error".into())
    );
    assert!(summary(json!([]), json!([external, external])).is_err());
}

#[test]
fn changing_test_merge_discards_ci_read_between_pr_snapshots() {
    let pr = json!({"state":"open","head":{"sha":"head"},"base":{"sha":"base"},"merge_commit_sha":"merge"});
    let before: Revision = serde_json::from_value(pr.clone()).unwrap();
    for (field, changed) in [
        ("base", json!({"sha":"new base"})),
        ("merge_commit_sha", json!("new merge")),
        ("merge_commit_sha", Value::Null),
    ] {
        let mut after = pr.clone();
        after[field] = changed;
        let after = serde_json::from_value(after).unwrap();
        assert_eq!(
            before.finish(&after, RevisionChecks::Passed),
            RevisionChecks::Registering
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn stale_merge_parents_wait_without_reading_ci() {
    use crate::forge::{Forge, RepoSlug};
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("gh");
    let head = "1".repeat(40);
    let base = "2".repeat(40);
    let merge = "3".repeat(40);
    let old = "4".repeat(40);
    let pr =
        json!({"state":"open","head":{"sha":head},"base":{"sha":base},"merge_commit_sha":merge});
    let forge = GhForge::new(RepoSlug::from_remote_url("https://github.com/o/r").unwrap())
        .with_program(program.clone());
    for (first, second) in [(&old, &head), (&base, &old)] {
        let parents = json!({"parents":[{"sha":first},{"sha":second}]});
        let script = format!(
            r#"#!/bin/sh
case "$4" in
'repos/o/r/pulls/7') echo '{pr}' ;;
'repos/o/r/git/commits/{merge}') echo '{parents}' ;;
*) exit 1 ;;
esac
"#
        );
        aura_core_types::test_support::write_executable(&program, &script).unwrap();
        assert_eq!(
            forge.revision_checks(7, &head, &base).await.unwrap(),
            RevisionChecks::Registering
        );
    }
}

#[cfg(unix)]
fn paginated_ci_script(head: &str, base: &str, merge: &str, last: &std::path::Path) -> String {
    let pr =
        json!({"state":"open","head":{"sha":head},"base":{"sha":base},"merge_commit_sha":merge});
    let parents = json!({"parents":[{"sha":base},{"sha":head}]});
    let first: Vec<_> = (0..100)
        .map(|id| json!({"context":format!("job-{id}"),"state":"success"}))
        .collect();
    let page = json!({"total_count":101,"statuses":first});
    format!(
        r#"#!/bin/sh
[ "$1 $2 $3 $5 $6" = 'api --method GET --hostname github.com' ] || exit 1
case "$4" in
'repos/o/r/pulls/7') echo '{pr}' ;;
'repos/o/r/git/commits/{merge}') echo '{parents}' ;;
'repos/o/r/commits/{head}/check-suites?per_page=100&page=1') echo '{{"total_count":1,"check_suites":[{{"id":9,"status":"queued","pull_requests":[{{"number":7}}]}}]}}' ;;
'repos/o/r/commits/{merge}/check-suites?per_page=100&page=1') echo '{{"total_count":0,"check_suites":[]}}' ;;
'repos/o/r/commits/{head}/check-runs?filter=latest&per_page=100&page=1'|'repos/o/r/commits/{merge}/check-runs?filter=latest&per_page=100&page=1') echo '{{"total_count":0,"check_runs":[]}}' ;;
'repos/o/r/commits/{head}/status?per_page=100&page=1') echo '{{"total_count":0,"statuses":[]}}' ;;
'repos/o/r/commits/{merge}/status?per_page=100&page=1') echo '{page}' ;;
'repos/o/r/commits/{merge}/status?per_page=100&page=2') cat '{}' ;;
*) exit 1 ;;
esac
"#,
        last.display()
    )
}

#[cfg(unix)]
#[tokio::test]
async fn exact_pr_merge_ci_and_later_pages_are_required() {
    use crate::forge::{Forge, RepoSlug};
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("gh");
    let head = "1".repeat(40);
    let merge = "2".repeat(40);
    let base = "3".repeat(40);
    let last = dir.path().join("last");
    std::fs::write(
        &last,
        r#"{"total_count":101,"statuses":[{"context":"review","state":"failure"}]}"#,
    )
    .unwrap();
    let script = paginated_ci_script(&head, &base, &merge, &last);
    aura_core_types::test_support::write_executable(&program, &script).unwrap();
    let forge = GhForge::new(RepoSlug::from_remote_url("https://github.com/o/r").unwrap())
        .with_program(program);
    assert_eq!(
        forge.revision_checks(7, &base, &base).await.unwrap(),
        RevisionChecks::HeadMoved
    );
    assert_eq!(
        forge.revision_checks(7, &head, &base).await.unwrap(),
        RevisionChecks::Failed("review: failure".into())
    );
    std::fs::write(
        &last,
        r#"{"total_count":101,"statuses":[{"context":"review","state":"success"}]}"#,
    )
    .unwrap();
    assert_eq!(
        forge.revision_checks(7, &head, &base).await.unwrap(),
        RevisionChecks::Pending("check suite 9".into())
    );
    std::fs::write(last, r#"{"total_count":101,"statuses":[]}"#).unwrap();
    assert!(forge.revision_checks(7, &head, &base).await.is_err());
}
