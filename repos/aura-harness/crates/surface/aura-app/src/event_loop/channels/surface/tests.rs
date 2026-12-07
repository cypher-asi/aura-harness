//! The surfacing rule: what a member's post may say, the result a report
//! makes, and the merge outcome lines.

use super::*;
use aura_exec_merge_queue::{
    Failure, MergeRequest, Origin, PrRef, QueueState, QueuedPush, RunOutcome,
};

#[test]
fn news_passes_the_screen_flat_on_one_line() {
    for text in [
        "Done: the footer links all work and the old redirect is gone.",
        "Blocked: the staging deploy needs a GitHub token nobody has.",
        "I picked Postgres over SQLite, as the plan recommends.\nThe doc records it.",
        "Found that the tokenizer drops emoji; the parser plan changes.",
        "Statusbar colors now follow the theme.",
        "Progress bar shows real percentages now.",
    ] {
        let screened = screen(text).unwrap_or_else(|why| panic!("{text}: {why:?}"));
        assert!(!screened.contains('\n'), "{screened}");
    }
}

#[test]
fn progress_status_logs_and_long_posts_are_refused() {
    let long = format!("The footer is fixed {}.", "and more ".repeat(40));
    let cases: &[(&str, Refusal)] = &[
        ("", Refusal::Empty),
        ("   \n ", Refusal::Empty),
        ("Starting on the footer now.", Refusal::Progress),
        ("Still working on the parser.", Refusal::Progress),
        ("Working on it.", Refusal::Progress),
        ("Let me check the tests first.", Refusal::Progress),
        ("I'll look at it next.", Refusal::Progress),
        ("Checking the build.", Refusal::Progress),
        ("Status: 3 of 5 done.", Refusal::Progress),
        ("**Update:** halfway there.", Refusal::Progress),
        ("```\nerror[E0308]\n```", Refusal::Log),
        (
            "error[E0308]: mismatched types\n --> src/a.rs:3\n  |",
            Refusal::Log,
        ),
        ("One. Two. Three.", Refusal::TooManySentences),
        (long.as_str(), Refusal::TooLong),
    ];
    for (text, refusal) in cases {
        assert_eq!(screen(text), Err(*refusal), "{text}");
    }
}

#[test]
fn a_repeat_is_refused_per_member() {
    let surfaced = Surfaced::default();
    let (one, two) = (AgentId::new([1; 32]), AgentId::new([2; 32]));
    assert!(surfaced.claim(one, "Landed in main: aura/x."));
    assert!(!surfaced.claim(one, "landed in MAIN: aura/x"), "same news");
    assert!(
        surfaced.claim(two, "Landed in main: aura/x."),
        "another member"
    );
    assert!(surfaced.claim(one, "Didn't land in main: aura/x: conflict."));
}

#[test]
fn old_posts_are_forgotten() {
    let surfaced = Surfaced::default();
    let member = AgentId::new([1; 32]);
    assert!(surfaced.claim(member, "first news"));
    for n in 0..REMEMBERED {
        assert!(surfaced.claim(member, &format!("news {n}")));
    }
    assert!(surfaced.claim(member, "first news"), "fell out of memory");
}

#[test]
fn a_report_leads_with_its_opening_sentences() {
    let cases: &[(&str, &str)] = &[
        (
            "Built the footer. All links work. Tests pass.\n\nDetails follow.",
            "Built the footer. All links work.",
        ),
        (
            "## Report\n\n**Done:** the parser handles emoji.\n\n- a.rs\n- b.rs",
            "Done: the parser handles emoji.",
        ),
        (
            "What I built:\n- Members post results in the channel.\n- Tests.",
            "Members post results in the channel.",
        ),
        (
            "Fixed the build\non Windows. It was the path separator.",
            "Fixed the build on Windows. It was the path separator.",
        ),
        ("Shipped v1.2.3 to the queue", "Shipped v1.2.3 to the queue"),
    ];
    for (report, lead) in cases {
        assert_eq!(lead_of(report).as_deref(), Some(*lead), "{report}");
    }
    assert_eq!(lead_of("(finished without a word)"), None);
    assert_eq!(lead_of("## Only a heading\n```\ncode\n```"), None);
}

#[test]
fn a_long_lead_is_cut_at_a_word() {
    let report = format!("Done {}.", "word ".repeat(100));
    let lead = lead_of(&report).unwrap_or_default();
    assert!(lead.chars().count() <= MAX_CHARS, "{lead}");
    assert!(lead.ends_with('…'), "{lead}");
    assert!(screen(&lead).is_ok());
}

#[test]
fn a_kind_is_one_of_four_words() {
    for kind in PostKind::ALL {
        assert_eq!(PostKind::parse(kind.word()), Some(kind));
    }
    assert_eq!(PostKind::parse("progress"), None);
    assert_eq!(PostKind::parse("result"), None);
}

/// An entry of `aura/x-rus1` that ran and ended as `outcome`.
fn ended(outcome: RunOutcome) -> MergeEntry {
    let mut state = QueueState::default();
    let id = state
        .enqueue(
            MergeRequest {
                push: QueuedPush {
                    branch: "aura/x-rus1".to_string(),
                    head: "0123456789".to_string(),
                    remote: Some("origin".to_string()),
                },
                origin: Origin::default(),
            },
            chrono::Utc::now(),
        )
        .id()
        .clone();
    state.claim_next(chrono::Utc::now());
    state
        .finish(&id, outcome, chrono::Utc::now())
        .unwrap_or_else(|| panic!("{id} finished"))
}

fn pr() -> PrRef {
    PrRef {
        node_id: None,
        number: 12,
        url: "https://github.com/o/r/pull/12".to_string(),
    }
}

#[test]
fn a_real_failure_says_why_in_one_line() {
    let entry = ended(RunOutcome::Failed(Failure {
        pr: Some(pr()),
        ..Failure::new(
            FailureKind::Check,
            "test `cargo test` ended with exit 101.\nlong output",
        )
    }));
    assert_eq!(
        merge_line(&entry, "main").as_deref(),
        Some("Didn't land in main: aura/x-rus1 (#12): test `cargo test` ended with exit 101.")
    );
}

#[test]
fn a_cancelled_or_superseded_entry_posts_nothing() {
    let cancelled = ended(RunOutcome::Failed(Failure::new(
        FailureKind::Cancelled,
        "cancelled by the user",
    )));
    assert_eq!(merge_line(&cancelled, "main"), None);
    let mut superseded = ended(RunOutcome::Failed(Failure::new(FailureKind::Check, "x")));
    superseded.superseded_by = Some(superseded.id.clone());
    assert_eq!(merge_line(&superseded, "main"), None);
}

#[test]
fn a_landing_names_the_branch_and_pr() {
    let mut entry = ended(RunOutcome::Failed(Failure::new(FailureKind::Check, "x")));
    entry.status = MergeStatus::Merged;
    entry.pr = Some(pr());
    assert_eq!(
        merge_line(&entry, "main").as_deref(),
        Some("Landed in main: aura/x-rus1 at 01234567 (#12).")
    );
}
