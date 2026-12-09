#![allow(clippy::unwrap_used)]

use super::*;
use serde_json::{json, Value};

fn run(id: u64, suite: u64, status: &str, conclusion: Option<&str>, prs: &[Value]) -> Value {
    json!({"id":id,"check_suite":{"id":suite},"name":"test","status":status,
        "conclusion":conclusion,"pull_requests":prs})
}

fn summary(runs: Value, statuses: Value) -> Result<RevisionChecks, ForgeError> {
    gated_summary(&CheckGate::All, runs, statuses)
}

fn gated_summary(
    gate: &CheckGate,
    runs: Value,
    statuses: Value,
) -> Result<RevisionChecks, ForgeError> {
    let mut result = RevisionChecks::Empty;
    let mut counted = Counted::new(gate);
    let statuses = serde_json::from_value(statuses).unwrap();
    collect_statuses(statuses, &mut counted, &mut result)?;
    collect_runs(
        Some(7),
        serde_json::from_value(runs).unwrap(),
        &mut counted,
        &mut result,
    )?;
    if let Some(missing) = counted.missing() {
        observe(&mut result, missing);
    }
    Ok(result)
}

/// PR 7's checks at `head` on `base`, every one counted.
async fn read_all(forge: &GhForge, head: &str, base: &str) -> Result<RevisionChecks, ForgeError> {
    use crate::forge::Forge;
    forge.revision_checks(7, head, base, &CheckGate::All).await
}

fn required(names: &[&str]) -> CheckGate {
    CheckGate::Required(names.iter().map(ToString::to_string).collect())
}

/// Only the required checks count: a hung job or a red status that no
/// rule requires holds nothing up, and a required one not reported yet
/// is pending under its name.
#[test]
fn a_required_gate_counts_only_the_checks_it_names() {
    let hung = run(1, 10, "in_progress", None, &[]);
    let red = json!({"context":"deploy","state":"failure"});
    let lint = json!({"context":"lint","state":"success"});
    let gated = |gate: &CheckGate| gated_summary(gate, json!([hung]), json!([red, lint])).unwrap();
    assert_eq!(gated(&required(&["lint"])), RevisionChecks::Passed);
    assert_eq!(
        gated(&required(&["lint", "test"])),
        RevisionChecks::Pending("test".into())
    );
    assert_eq!(
        gated(&required(&["deploy"])),
        RevisionChecks::Failed("deploy: failure".into())
    );
    assert_eq!(
        gated(&required(&["lint", "security"])),
        RevisionChecks::Pending("security (required, not reported yet)".into())
    );
    assert_eq!(
        gated(&CheckGate::All),
        RevisionChecks::Failed("deploy: failure".into())
    );
}

/// A required gate reads no check suite: a running suite whose required
/// job passed is not waited on.
#[cfg(unix)]
#[tokio::test]
async fn a_required_gate_ignores_check_suites() {
    use crate::forge::{Forge, RepoSlug};
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("gh");
    let (head, base) = ("1".repeat(40), "2".repeat(40));
    let script = suite_script(&head, &base);
    aura_core_types::test_support::write_executable(&program, &script).unwrap();
    let forge = GhForge::new(RepoSlug::from_remote_url("https://github.com/o/r").unwrap())
        .with_program(program);
    let suite = json!({"id":9,"status":"in_progress","conclusion":null,"pull_requests":[]});
    let page = json!({"total_count":1,"check_suites":[suite]});
    std::fs::write(dir.path().join("suites"), page.to_string()).unwrap();
    let job = run(1, 9, "completed", Some("success"), &[]);
    let runs = json!({"total_count":1,"check_runs":[job]});
    std::fs::write(dir.path().join("runs"), runs.to_string()).unwrap();
    let read = |gate| {
        let forge = forge.clone();
        let (head, base) = (head.clone(), base.clone());
        async move { forge.revision_checks(7, &head, &base, &gate).await.unwrap() }
    };
    assert_eq!(read(required(&["test"])).await, RevisionChecks::Passed);
    assert_eq!(
        read(CheckGate::All).await,
        RevisionChecks::Pending("check suite 9".into())
    );
}

#[test]
fn latest_applicable_attempt_wins_but_not_over_an_independent_suite() {
    let old = run(1, 10, "completed", Some("failure"), &[]);
    let new = run(2, 10, "in_progress", None, &[json!({"number":7})]);
    let unrelated = run(3, 10, "completed", Some("success"), &[json!({"number":8})]);
    assert_eq!(
        summary(json!([unrelated, new, old]), json!([])).unwrap(),
        RevisionChecks::Pending("test".into())
    );
    let other = run(4, 11, "completed", Some("skipped"), &[]);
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
        let check = run(1, 10, "completed", Some(conclusion), &[]);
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
    for (field, changed, expected) in [
        ("base", json!({"sha":"new base"}), RevisionChecks::HeadMoved),
        (
            "merge_commit_sha",
            json!("new merge"),
            RevisionChecks::Registering,
        ),
        ("merge_commit_sha", Value::Null, RevisionChecks::Registering),
    ] {
        let mut after = pr.clone();
        after[field] = changed;
        let after = serde_json::from_value(after).unwrap();
        assert_eq!(before.finish(&after, RevisionChecks::Passed), expected);
    }
}

#[cfg(unix)]
#[tokio::test]
async fn stale_merge_parents_wait_without_reading_ci() {
    use crate::forge::RepoSlug;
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
            read_all(&forge, &head, &base).await.unwrap(),
            RevisionChecks::Registering
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn closed_pr_fails_on_either_bookend_even_if_its_head_moved() {
    use crate::forge::RepoSlug;
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("gh");
    let head = "1".repeat(40);
    let base = "2".repeat(40);
    let open =
        json!({"state":"open","head":{"sha":head},"base":{"sha":base},"merge_commit_sha":head});
    let closed = json!({"state":"closed","head":{"sha":base},"base":{"sha":base}});
    let script = format!(
        r#"#!/bin/sh
case "$4" in
'repos/o/r/pulls/7')
    if [ -f "$0.open" ]; then rm "$0.open"; echo '{open}'; else echo '{closed}'; fi ;;
'repos/o/r/commits/{head}/check-suites?per_page=100&page=1') echo '{{"total_count":0,"check_suites":[]}}' ;;
'repos/o/r/commits/{head}/check-runs?filter=latest&per_page=100&page=1') echo '{{"total_count":0,"check_runs":[]}}' ;;
'repos/o/r/commits/{head}/status?per_page=100&page=1') echo '{{"total_count":0,"statuses":[]}}' ;;
*) exit 1 ;;
esac
"#
    );
    aura_core_types::test_support::write_executable(&program, &script).unwrap();
    let forge = GhForge::new(RepoSlug::from_remote_url("https://github.com/o/r").unwrap())
        .with_program(program);
    for initially_open in [false, true] {
        if initially_open {
            std::fs::write(dir.path().join("gh.open"), "").unwrap();
        }
        let error = read_all(&forge, &head, &base).await.unwrap_err();
        assert!(
            matches!(error, ForgeError::Failed(message) if message == "PR #7 is no longer open")
        );
    }
}

#[cfg(unix)]
fn suite_script(head: &str, base: &str) -> String {
    let pr =
        json!({"state":"open","head":{"sha":head},"base":{"sha":base},"merge_commit_sha":head});
    format!(
        r#"#!/bin/sh
cd "$(dirname "$0")" || exit 1
case "$4" in
'repos/o/r/pulls/7') echo '{pr}' ;;
'repos/o/r/commits/{head}/check-suites?per_page=100&page=1') cat suites ;;
'repos/o/r/commits/{head}/check-runs?filter=latest&per_page=100&page=1') cat runs ;;
'repos/o/r/commits/{head}/status?per_page=100&page=1') echo '{{"total_count":0,"statuses":[]}}' ;;
*) exit 1 ;;
esac
"#
    )
}

#[cfg(unix)]
#[tokio::test]
async fn jobless_suite_reports_its_outcome_but_a_failed_job_reports_its_name() {
    use crate::forge::RepoSlug;
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("gh");
    let head = "1".repeat(40);
    let base = "2".repeat(40);
    let script = suite_script(&head, &base);
    aura_core_types::test_support::write_executable(&program, &script).unwrap();
    let forge = GhForge::new(RepoSlug::from_remote_url("https://github.com/o/r").unwrap())
        .with_program(program);
    let runs = dir.path().join("runs");
    std::fs::write(&runs, r#"{"total_count":0,"check_runs":[]}"#).unwrap();
    for (status, conclusion, expected) in [
        (
            "queued",
            None,
            RevisionChecks::Pending("check suite 9".into()),
        ),
        ("completed", Some("success"), RevisionChecks::Passed),
        (
            "completed",
            Some("failure"),
            RevisionChecks::Failed("check suite 9: failure".into()),
        ),
    ] {
        let suite = json!({"id":9,"status":status,"conclusion":conclusion,"pull_requests":[]});
        let page = json!({"total_count":1,"check_suites":[suite]});
        std::fs::write(dir.path().join("suites"), page.to_string()).unwrap();
        assert_eq!(read_all(&forge, &head, &base).await.unwrap(), expected);
    }
    let job = run(1, 9, "completed", Some("timed_out"), &[]);
    std::fs::write(
        runs,
        json!({"total_count":1,"check_runs":[job]}).to_string(),
    )
    .unwrap();
    assert_eq!(
        read_all(&forge, &head, &base).await.unwrap(),
        RevisionChecks::Failed("test: timed_out".into())
    );
}

/// An app's suite that stays queued with no check run (render, cursor and
/// vercel on every commit) holds nothing up once it is past
/// [`SILENT_SUITE_AFTER`]; a young empty suite, one with runs, or one
/// missing the fields still counts.
#[test]
fn a_suite_with_no_check_run_is_ignored_once_it_is_silent() {
    let now: DateTime<Utc> = "2026-12-08T20:30:00Z".parse().unwrap();
    let suite = |id: u64, status: &str, runs: Option<usize>, at: &str| {
        json!({"id":id,"status":status,"conclusion":null,"pull_requests":[],
            "app":{"slug":"vercel"},"latest_check_runs_count":runs,"created_at":at})
    };
    let read = |suites: Value| {
        let mut result = RevisionChecks::Empty;
        let suites = serde_json::from_value(suites).unwrap();
        collect_suites(7, suites, &Counted::new(&CheckGate::All), now, &mut result).unwrap();
        result
    };
    let old = "2026-12-08T20:17:17Z";
    let done = json!({"id":1,"status":"completed","conclusion":"success","pull_requests":[]});
    assert_eq!(
        read(json!([done, suite(2, "queued", Some(0), old)])),
        RevisionChecks::Passed
    );
    let pending = |id: u64| RevisionChecks::Pending(format!("check suite {id} (vercel)"));
    assert_eq!(
        read(json!([suite(3, "queued", Some(0), "2026-12-08T20:29:30Z")])),
        pending(3)
    );
    assert_eq!(
        read(json!([suite(4, "in_progress", Some(1), old)])),
        pending(4)
    );
    assert_eq!(read(json!([suite(5, "queued", None, old)])), pending(5));
}

/// A running job is named rather than its running suite: the land step
/// says which check it waits on.
#[cfg(unix)]
#[tokio::test]
async fn a_running_job_is_named_over_its_running_suite() {
    use crate::forge::RepoSlug;
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("gh");
    let (head, base) = ("1".repeat(40), "2".repeat(40));
    let script = suite_script(&head, &base);
    aura_core_types::test_support::write_executable(&program, &script).unwrap();
    let forge = GhForge::new(RepoSlug::from_remote_url("https://github.com/o/r").unwrap())
        .with_program(program);
    let suite = json!({"id":9,"status":"in_progress","conclusion":null,"pull_requests":[]});
    let page = json!({"total_count":1,"check_suites":[suite]});
    std::fs::write(dir.path().join("suites"), page.to_string()).unwrap();
    let job = run(1, 9, "in_progress", None, &[]);
    let runs = json!({"total_count":1,"check_runs":[job]});
    std::fs::write(dir.path().join("runs"), runs.to_string()).unwrap();
    assert_eq!(
        read_all(&forge, &head, &base).await.unwrap(),
        RevisionChecks::Pending("test".into())
    );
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
    use crate::forge::RepoSlug;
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
        read_all(&forge, &base, &base).await.unwrap(),
        RevisionChecks::HeadMoved
    );
    // A matching head and internally consistent merge are not enough when
    // GitHub's PR base differs from the target commit tested by the queue.
    let tested_base = "4".repeat(40);
    assert_eq!(
        read_all(&forge, &head, &tested_base).await.unwrap(),
        RevisionChecks::HeadMoved
    );
    assert_eq!(
        read_all(&forge, &head, &base).await.unwrap(),
        RevisionChecks::Failed("review: failure".into())
    );
    std::fs::write(
        &last,
        r#"{"total_count":101,"statuses":[{"context":"review","state":"success"}]}"#,
    )
    .unwrap();
    assert_eq!(
        read_all(&forge, &head, &base).await.unwrap(),
        RevisionChecks::Pending("check suite 9".into())
    );
    std::fs::write(last, r#"{"total_count":101,"statuses":[]}"#).unwrap();
    assert!(read_all(&forge, &head, &base).await.is_err());
}
