use super::super::supervisor::{decide, Reach};
use super::*;
use chrono::Duration;

const OLD: &str = "37271e947176";
const NEW: &str = "b545e3d310b7";

fn at(minute: i64) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-08T17:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
        + Duration::minutes(minute)
}

/// A run of the runner's, of `branch`, started at `minute`, ending as
/// `outcome` for `cause` in the land step, saying `reason`.
fn run(branch: &str, minute: i64, outcome: &str, cause: &str, reason: &str) -> RunRecord {
    serde_json::from_value(serde_json::json!({
        "by": "runner:aura-queue-zpay",
        "entries": [{"id": format!("q-{branch}-{minute}"), "branch": branch}],
        "started_at": at(minute),
        "ended_at": at(minute + 30),
        "steps": [{"stage": "land", "started_at": at(minute + 1)}],
        "outcome": outcome,
        "cause": cause,
        "reason": reason,
    }))
    .unwrap()
}

fn stall(branch: &str, minute: i64) -> RunRecord {
    run(
        branch,
        minute,
        "interrupted",
        "stall",
        "a step stalled past its limit",
    )
}

fn landing(branch: &str, minute: i64) -> RunRecord {
    let mut landed = run(branch, minute, "landed", "clean", "");
    landed.landed_entries = 1;
    landed
}

fn on_new_build() -> Probation {
    Probation {
        build: NEW.to_string(),
        previous: Some(OLD.to_string()),
        since: at(0),
    }
}

/// Newest first, as the record reads.
fn newest_first(mut runs: Vec<RunRecord>) -> Vec<RunRecord> {
    runs.reverse();
    runs
}

#[test]
fn three_stalls_on_the_new_build_landing_nothing_reject_it() {
    let probation = on_new_build();
    let two = newest_first(vec![
        landing("q42", -240),
        stall("q43", 0),
        stall("q43", 31),
    ]);
    assert_eq!(judge(&probation, &two), Verdict::OnProbation);
    let three = newest_first(vec![
        landing("q42", -240),
        stall("q43", 0),
        stall("q43", 31),
        stall("q44", 62),
    ]);
    let Verdict::Rejected(why) = judge(&probation, &three) else {
        panic!("rejected");
    };
    assert!(why.contains("3 runs in a row"), "{why}");
    assert!(why.contains("stalled in the land step"), "{why}");
}

#[test]
fn a_landing_on_the_new_build_ends_its_probation() {
    let runs = newest_first(vec![
        stall("a", 0),
        stall("b", 31),
        landing("c", 62),
        stall("d", 93),
    ]);
    assert_eq!(judge(&on_new_build(), &runs), Verdict::Passed);
}

#[test]
fn trouble_the_build_before_had_too_is_not_the_new_builds() {
    let runs = newest_first(vec![
        landing("q40", -300),
        stall("q41", -200),
        stall("q43", 0),
        stall("q44", 31),
        stall("q45", 62),
    ]);
    assert_eq!(
        judge(&on_new_build(), &runs),
        Verdict::OnProbation,
        "the old build stalled in the land step too"
    );
}

#[test]
fn an_entry_failing_on_its_own_starts_the_count_again() {
    let own = run(
        "x",
        40,
        "failed",
        "entry",
        "test `cargo test` ended with exit 101",
    );
    let runs = newest_first(vec![
        stall("a", 0),
        stall("b", 20),
        own,
        stall("c", 60),
        stall("d", 80),
    ]);
    assert_eq!(judge(&on_new_build(), &runs), Verdict::OnProbation);
}

#[test]
fn the_same_failure_on_different_branches_is_trouble() {
    let check = |branch: &str, minute, pr| {
        run(
            branch,
            minute,
            "failed",
            "entry",
            &format!("GitHub check render failed on PR #{pr} at 0123abcd4567"),
        )
    };
    let runs = newest_first(vec![
        check("a", 0, 51),
        check("b", 10, 52),
        check("c", 20, 53),
    ]);
    assert!(matches!(
        judge(&on_new_build(), &runs),
        Verdict::Rejected(_)
    ));
    let one_branch = newest_first(vec![
        check("a", 0, 51),
        check("a", 10, 51),
        check("a", 20, 51),
    ]);
    assert_eq!(
        judge(&on_new_build(), &one_branch),
        Verdict::OnProbation,
        "one branch failing again is that branch's"
    );
}

#[test]
fn only_the_runners_runs_since_its_new_build_count() {
    let mut ours = stall("a", 10);
    ours.by = None;
    let runs = newest_first(vec![
        landing("y", -60),
        ours,
        stall("b", 20),
        stall("c", 40),
    ]);
    assert_eq!(
        judge(&on_new_build(), &runs),
        Verdict::OnProbation,
        "the hub's own run isn't the runner's"
    );
    let mut probation = on_new_build();
    probation.since = at(30);
    let runs = newest_first(vec![
        landing("y", -60),
        stall("a", 0),
        stall("b", 20),
        stall("c", 40),
    ]);
    assert_eq!(
        judge(&probation, &runs),
        Verdict::OnProbation,
        "a and b ran on the build before; their stall is its own"
    );
}

fn facts(node: &str, outdated: Option<&str>, now: DateTime<Utc>) -> Facts {
    Facts {
        reach: Reach::Answers,
        node: Some(node.to_string()),
        outdated: outdated.map(str::to_string),
        ..Facts::of(&[], now)
    }
}

#[test]
fn a_runner_found_on_the_hubs_new_build_goes_on_probation_and_a_rejected_one_is_rolled_back() {
    let mut ladder = Ladder::default();
    assert_eq!(
        decide(&facts(OLD, Some(NEW), at(-10)), &mut ladder),
        Action::Upgrade
    );
    assert_eq!(ladder.probation, None, "first sight is no change");
    decide(&facts(NEW, None, at(0)), &mut ladder);
    let probation = ladder.probation.clone().unwrap();
    assert_eq!(probation.build, NEW);
    assert_eq!(probation.previous.as_deref(), Some(OLD));

    let mut troubled = facts(NEW, None, at(100));
    troubled.runs = newest_first(vec![stall("a", 1), stall("b", 32), stall("c", 63)]);
    let action = decide(&troubled, &mut ladder);
    let Action::RollBack {
        build,
        previous,
        why,
    } = action
    else {
        panic!("{action:?}");
    };
    assert_eq!((build.as_str(), previous.as_deref()), (NEW, Some(OLD)));
    assert!(why.contains("stalled"), "{why}");
    assert_eq!(ladder.probation, None);
    assert_eq!(
        ladder.rejected.as_ref().map(|r| r.build.as_str()),
        Some(NEW)
    );
}

#[test]
fn a_rejected_build_is_not_offered_again_until_the_hubs_build_changes() {
    let mut ladder = Ladder {
        node: Some(NEW.to_string()),
        rejected: Some(Rejected {
            build: NEW.to_string(),
            previous: Some(OLD.to_string()),
            why: "stalls".to_string(),
        }),
        ..Ladder::default()
    };
    let rolled_back = facts(OLD, Some(NEW), at(200));
    assert_eq!(decide(&rolled_back, &mut ladder), Action::Wait);
    assert_eq!(
        ladder.probation, None,
        "the build put back isn't on probation"
    );
    let later = facts(OLD, Some(NEW), at(200) + Duration::hours(7));
    assert_eq!(
        decide(&later, &mut ladder),
        Action::Wait,
        "not every 6 hours either"
    );
    let rebuilt = facts(OLD, Some("c0ffee123456"), at(500));
    assert_eq!(decide(&rebuilt, &mut ladder), Action::Upgrade);
    assert_eq!(ladder.rejected, None);
}

#[test]
fn a_ladder_from_before_probation_reads_without_it() {
    let ladder: Ladder = serde_json::from_str(r#"{"recycles":1}"#).unwrap();
    assert_eq!(
        (ladder.node, ladder.probation, ladder.rejected),
        (None, None, None)
    );
}
