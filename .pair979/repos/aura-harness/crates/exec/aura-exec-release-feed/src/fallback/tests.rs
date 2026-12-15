use super::*;

fn landing(branch: Option<&str>, subject: &str) -> Landing {
    Landing {
        commit: "abcd".to_string(),
        landed_ms: 1,
        branch: branch.map(str::to_string),
        entry: None,
        pr: None,
        author: None,
        subject: subject.to_string(),
    }
}

fn input(subjects: &[&str], fragment: Option<&str>, files: &[&str]) -> LandingInput {
    LandingInput {
        subjects: subjects.iter().map(ToString::to_string).collect(),
        fragments: fragment
            .map(|text| vec![("changelog.d/x.md".to_string(), text.to_string())])
            .unwrap_or_default(),
        files: files.iter().map(ToString::to_string).collect(),
        ..LandingInput::default()
    }
}

const FRAGMENT: &str = "### Channels show how many agents work\n\n##### Fixed\n\n- Each row of CHANNELS ends in a count. It follows agents as they\n  start and stop. Pointing at it opens a card.\n- A second note.\n";

#[test]
fn a_fragment_gives_the_title_kind_and_first_bullet_cut_to_two_sentences() {
    let files = ["repos/aura-harness/crates/surface/aura-app/src/x.rs"];
    let note = fallback(
        &landing(Some("aura/x-rus1"), "Merge"),
        &input(&["Count agents"], Some(FRAGMENT), &files),
    );
    assert_eq!(note.title, "Channels show how many agents work");
    assert_eq!(note.kind, ReleaseKind::Fix);
    assert_eq!(
        note.summary,
        "Each row of CHANNELS ends in a count. It follows agents as they start and stop."
    );
    assert_eq!(note.area, "app");
}

#[test]
fn fragment_headings_map_to_kinds() {
    let cases = [
        ("Added", ReleaseKind::Feature),
        ("Changed", ReleaseKind::Feature),
        ("Security", ReleaseKind::Fix),
        ("Removed", ReleaseKind::Chore),
    ];
    for (heading, kind) in cases {
        let text = format!("### T\n\n##### {heading}\n\n- Note.\n");
        let note = fallback(&landing(None, "s"), &input(&[], Some(&text), &[]));
        assert_eq!(note.kind, kind, "{heading}");
    }
}

#[test]
fn without_a_fragment_the_subject_branch_and_files_give_the_kind() {
    let cases = [
        (
            "fix(agent): prevent loop stall",
            None,
            &["src/a.rs"][..],
            ReleaseKind::Fix,
        ),
        (
            "feat: streaming",
            None,
            &["src/a.rs"][..],
            ReleaseKind::Feature,
        ),
        (
            "Tidy",
            Some("aura/split-big-file-rus3"),
            &["src/a.rs"][..],
            ReleaseKind::Refactor,
        ),
        (
            "Tidy",
            Some("aura/queue-bugfix-rus3"),
            &["src/a.rs"][..],
            ReleaseKind::Fix,
        ),
        (
            "Notes",
            None,
            &["docs/a.md", "README.md"][..],
            ReleaseKind::Docs,
        ),
        (
            "More",
            None,
            &["crates/x/tests/it/a.rs"][..],
            ReleaseKind::Tests,
        ),
        ("Bump", None, &["Cargo.lock"][..], ReleaseKind::Chore),
    ];
    for (subject, branch, files, kind) in cases {
        let note = fallback(&landing(branch, "Merge x"), &input(&[subject], None, files));
        assert_eq!(note.kind, kind, "{subject} {branch:?}");
        assert_eq!(note.title, subject);
        assert_eq!(note.summary, format!("{subject}."));
    }
}

#[test]
fn a_landing_with_nothing_read_is_titled_from_its_subject() {
    let note = fallback(
        &landing(None, "Update task records"),
        &LandingInput::default(),
    );
    assert_eq!(note.title, "Update task records");
    assert_eq!(note.area, "aura");
    assert_eq!(note.kind, ReleaseKind::Chore);
}

#[test]
fn long_titles_and_summaries_are_cut_at_a_word() {
    let long = "word ".repeat(40);
    let note = fallback(&landing(None, &long), &LandingInput::default());
    assert!(note.title.chars().count() <= MAX_TITLE);
    assert!(note.title.ends_with("..."));
    assert!(note.summary.chars().count() <= MAX_SUMMARY);
}
