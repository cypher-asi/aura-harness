use super::*;
use crate::events::EntryCommitView;
use chrono::Duration;

fn text_of(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

fn ago(now: DateTime<Local>, minutes: i64) -> String {
    (now - Duration::minutes(minutes)).to_rfc3339()
}

fn landed(now: DateTime<Local>) -> MergeEntryView {
    MergeEntryView {
        id: "q1383".into(),
        branch: "aura/retry-cleanup-rus655".into(),
        head: "39b3d424".into(),
        state: MergeStateView::Merged,
        queued_at: ago(now, 20),
        started_at: Some(ago(now, 16)),
        finished_at: Some(ago(now, 7)),
        merged: Some("c9827ec7".into()),
        pr: Some("https://github.com/o/r/pull/844".into()),
        tested_on: Some("aura-queue-8ca31cee".into()),
        commits: (0..7)
            .map(|n| EntryCommitView {
                sha: format!("{n:08}"),
                subject: format!("Commit {n}"),
            })
            .collect(),
        commit_count: 12,
        ..MergeEntryView::default()
    }
}

fn lines_of(entry: &MergeEntryView, todos: &[DeliveredTodo], now: DateTime<Local>) -> Vec<String> {
    let card = MergeCard {
        entry,
        todos,
        owner: Some("RUS655"),
        running: 0,
        now,
        host_icons: false,
    };
    card_lines(&card, 44, &Theme::cyber())
        .iter()
        .map(text_of)
        .collect()
}

#[test]
fn a_landed_merge_shows_its_todos_commits_and_facts() {
    let now = Local::now();
    let todos = [DeliveredTodo {
        text: "Retry archive of finished members".into(),
        by: Some("RUS655".into()),
        done: true,
    }];
    let lines = lines_of(&landed(now), &todos, now);
    assert_eq!(lines[0], "q1383 retry-cleanup-rus655");
    assert_eq!(lines[1], "● landed 7 minutes ago");
    assert!(lines.contains(&"Todos · 1".to_string()), "{lines:#?}");
    let todo = lines
        .iter()
        .find(|line| line.contains("Retry archive"))
        .unwrap();
    assert!(
        todo.starts_with("✓ ") && todo.ends_with(" RUS655"),
        "{todo}"
    );
    assert_eq!(
        crate::renderer::display_width(todo),
        44,
        "the code at the end"
    );
    assert!(lines.contains(&"Commits · 12".to_string()));
    assert!(lines.contains(&"00000000 Commit 0".to_string()));
    assert!(
        !lines.iter().any(|line| line.contains("Commit 5")),
        "five shown"
    );
    assert!(lines.contains(&"+7 more".to_string()), "{lines:#?}");
    for fact in [
        "PR       #844",
        "Branch   aura/retry-cleanup-rus655",
        "Owner    RUS655",
        "Queued   20 minutes ago",
        "Tested   waited 4 min · ran 9 min",
        "Landed   7 minutes ago",
        "Merge    c9827ec7",
        "Runner   aura-queue-8ca31cee",
    ] {
        assert!(lines.contains(&fact.to_string()), "{fact:?} in {lines:#?}");
    }
    for line in &lines {
        assert!(crate::renderer::display_width(line) <= 44, "{line:?}");
    }
}

#[test]
fn a_failed_merge_says_why_and_a_bare_one_says_what_it_lacks() {
    let now = Local::now();
    let failed = MergeEntryView {
        id: "q9".into(),
        branch: "aura/x".into(),
        state: MergeStateView::Failed,
        queued_at: ago(now, 30),
        finished_at: Some(ago(now, 5)),
        attempts: 2,
        failing_tests: vec!["parser::escapes".into(), "parser::quotes".into()],
        ..MergeEntryView::default()
    };
    let lines = lines_of(&failed, &[], now);
    assert!(
        lines.contains(&"Reason   parser::escapes and 1 more".to_string()),
        "{lines:#?}"
    );
    assert!(lines.contains(&"Failed   5 minutes ago · attempt 2".to_string()));
    assert!(lines.contains(&"No linked todos".to_string()));
    assert!(lines.contains(&"No commits recorded".to_string()));
    assert!(
        !lines.iter().any(|line| line.starts_with("Merge")),
        "it never landed"
    );
    assert!(
        !lines.iter().any(|line| line.starts_with("Tested")),
        "it never ran"
    );
}

#[test]
fn a_waiting_merge_says_what_it_waits_for() {
    let now = Local::now();
    let waiting = MergeEntryView {
        id: "q10".into(),
        branch: "aura/y".into(),
        queued_at: ago(now, 3),
        waiting: Some("waits behind q9".into()),
        ..MergeEntryView::default()
    };
    let lines = lines_of(&waiting, &[], now);
    assert_eq!(lines[1], "● queued 3 minutes ago");
    assert!(
        lines.contains(&"Waits    waits behind q9".to_string()),
        "{lines:#?}"
    );
}

#[test]
fn prose_is_on_the_content_face_and_data_is_not() {
    let now = Local::now();
    let todos = [DeliveredTodo {
        text: "Draw the card".into(),
        by: None,
        done: false,
    }];
    let entry = landed(now);
    let card = MergeCard {
        entry: &entry,
        todos: &todos,
        owner: None,
        running: 0,
        now,
        host_icons: false,
    };
    let lines = card_lines(&card, 44, &Theme::cyber());
    let span = |needle: &str| {
        lines
            .iter()
            .flat_map(|line| &line.spans)
            .find(|span| span.content.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?}"))
            .style
    };
    assert!(crate::components::is_content(span("Draw the card")));
    assert!(crate::components::is_content(span("Commit 0")));
    assert!(!crate::components::is_content(span("00000000")));
    assert!(!crate::components::is_content(span("c9827ec7")));
}

/// The Owner line of `entry`'s card, `width` columns wide, where icons
/// are text (`hosted` off) or the front end's own.
fn owner_line(entry: &MergeEntryView, width: usize, hosted: bool) -> (String, Line<'static>) {
    let card = MergeCard {
        entry,
        todos: &[],
        owner: Some("RUS655"),
        running: 0,
        now: Local::now(),
        host_icons: hosted,
    };
    let line = card_lines(&card, width, &Theme::cyber())
        .into_iter()
        .find(|line| text_of(line).starts_with("Owner"))
        .expect("an Owner line");
    (text_of(&line), line)
}

#[test]
fn the_owner_has_a_cloud_only_when_it_shipped_from_a_cloud_machine() {
    let now = Local::now();
    let shipped = |from| MergeEntryView {
        shipped_from: from,
        ..landed(now)
    };
    for hosted in [false, true] {
        let cloud = PlacementView::Cloud.mark(hosted);
        let (said, line) = owner_line(&shipped(Some(PlacementView::Cloud)), 44, hosted);
        assert_eq!(said, format!("Owner    RUS655 {cloud}"));
        let mark = line.spans.last().expect("the cloud");
        assert_eq!(mark.content.as_ref(), cloud, "the MEMBERS list's cloud");
        assert_eq!(mark.style.fg, Some(Theme::cyber().colors.muted));

        let (local, _) = owner_line(&shipped(Some(PlacementView::Local)), 44, hosted);
        assert_eq!(local, "Owner    RUS655", "shipped from this computer");
        let (old, _) = owner_line(&shipped(None), 44, hosted);
        assert_eq!(old, "Owner    RUS655", "no record of where");
    }
}

#[test]
fn only_the_owner_line_has_the_cloud_and_a_narrow_card_keeps_it() {
    let now = Local::now();
    let cloud = PlacementView::Cloud.mark(false);
    let entry = MergeEntryView {
        shipped_from: Some(PlacementView::Cloud),
        ..landed(now)
    };
    let todos = [DeliveredTodo {
        text: "Retry archive of finished members".into(),
        by: Some("RUS655".into()),
        done: true,
    }];
    let lines = lines_of(&entry, &todos, now);
    let marked: Vec<&String> = (lines.iter())
        .filter(|line| line.contains(cloud.trim()))
        .collect();
    assert_eq!(marked, [&format!("Owner    RUS655 {cloud}")], "{lines:#?}");

    let width = FACT_LABEL_COLUMNS + 4 + crate::renderer::display_width(&cloud);
    let (said, _) = owner_line(&entry, width, false);
    assert!(said.ends_with(&format!(" {cloud}")), "{said:?}");
    assert!(crate::renderer::display_width(&said) <= width, "{said:?}");
}
