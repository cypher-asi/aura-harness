use super::*;
use crate::app::swarm::tree::tests::{by_code, entry};
use crate::events::{MergeLiveView, StageView};

/// A run that ended its merge step and is on `build`, with no usual
/// times: each step weighs the same, and an open one counts half.
fn testing(id: &str) -> MergeLiveView {
    let step = |name: &str, started: Option<i64>, ended: Option<i64>| StageView {
        stage: name.into(),
        started,
        ended,
        ..StageView::default()
    };
    MergeLiveView {
        id: id.into(),
        running: true,
        started: Some(100),
        stages: vec![
            step("merge", Some(100), Some(110)),
            step("build", Some(110), None),
        ],
        ..MergeLiveView::default()
    }
}

fn waiting(id: &str, place: usize) -> MergeLiveView {
    MergeLiveView {
        id: id.into(),
        place: Some(place),
        ..MergeLiveView::default()
    }
}

fn at(changed: &str, entry: MergeEntryView) -> MergeEntryView {
    MergeEntryView {
        changed_at: Some(changed.into()),
        ..entry
    }
}

fn badge_of_r1(entries: Vec<MergeEntryView>, live: Vec<MergeLiveView>) -> Option<MergeBadge> {
    let queue = MergeQueueView {
        entries,
        live,
        ..MergeQueueView::default()
    };
    merge_badges(&queue, 200, &by_code).remove("r1")
}

/// What one case gives `r1`: its name, the entries, the live runs and
/// the badge it should get.
struct Case {
    name: &'static str,
    entries: Vec<MergeEntryView>,
    live: Vec<MergeLiveView>,
    want: Option<MergeBadge>,
}

fn case(
    name: &'static str,
    entries: Vec<MergeEntryView>,
    live: Vec<MergeLiveView>,
    want: Option<MergeBadge>,
) -> Case {
    Case {
        name,
        entries,
        live,
        want,
    }
}

/// Cases of entries waiting or under test.
fn open_cases() -> Vec<Case> {
    use MergeStateView::{Merged, Queued, Running};
    let parked = MergeEntryView {
        parked: true,
        ..entry("q4", "r1", Queued)
    };
    let testing_badge = |step: Option<&str>, percent: Option<u8>| MergeBadge::Testing {
        step: step.map(str::to_string),
        percent,
    };
    vec![
        case(
            "under test, with its step and percent",
            vec![entry("q1", "r1", Running), entry("q2", "r1", Queued)],
            vec![testing("q1"), waiting("q2", 1)],
            Some(testing_badge(Some("build"), Some(75))),
        ),
        case(
            "under test, before its feed says",
            vec![entry("q1", "r1", Running)],
            Vec::new(),
            Some(testing_badge(None, None)),
        ),
        case(
            "waiting, at its place",
            vec![entry("q2", "r1", Queued), entry("q0", "r1", Merged)],
            vec![waiting("q2", 2)],
            Some(MergeBadge::Queued { place: Some(2) }),
        ),
        case("parked", vec![parked], Vec::new(), Some(MergeBadge::Parked)),
    ]
}

/// Cases of finished entries, and of entries that are not `r1`'s to show.
fn other_cases() -> Vec<Case> {
    use MergeStateView::{Failed, Merged, Running, Superseded};
    let nobodys = MergeEntryView {
        agent: None,
        ..entry("q9", "r1", Running)
    };
    vec![
        case(
            "landed",
            vec![entry("q3", "r1", Merged)],
            Vec::new(),
            Some(MergeBadge::Landed),
        ),
        case(
            "the newest finished wins",
            vec![
                at("2026-01-01T10:00:00Z", entry("q5", "r1", Merged)),
                at("2026-01-01T11:00:00Z", entry("q6", "r1", Failed)),
            ],
            Vec::new(),
            Some(MergeBadge::Failed),
        ),
        case(
            "superseded is history",
            vec![entry("q7", "r1", Superseded)],
            Vec::new(),
            None,
        ),
        case(
            "another agent's",
            vec![entry("q8", "r2", Running)],
            Vec::new(),
            None,
        ),
        case("an entry naming no one", vec![nobodys], Vec::new(), None),
    ]
}

#[test]
fn each_member_gets_the_entry_that_says_most_about_it_now() {
    for case in open_cases().into_iter().chain(other_cases()) {
        assert_eq!(
            badge_of_r1(case.entries, case.live),
            case.want,
            "{}",
            case.name
        );
    }
}

#[test]
fn a_badge_reads_as_the_row_says_it() {
    let cases = [
        (
            MergeBadge::Testing {
                step: Some("build".into()),
                percent: Some(42),
            },
            "testing build 42%",
        ),
        (
            MergeBadge::Testing {
                step: None,
                percent: None,
            },
            "testing",
        ),
        (MergeBadge::Queued { place: Some(2) }, "queued #2"),
        (MergeBadge::Queued { place: None }, "queued"),
        (MergeBadge::Parked, "parked"),
        (MergeBadge::Landed, "landed"),
        (MergeBadge::Failed, "merge failed"),
    ];
    for (badge, said) in cases {
        assert_eq!(badge.label(), said);
    }
}
