//! QUEUE live: a running merge says its step and draws its progress
//! before its PR, which still opens and underlines alone; waiting merges
//! say their place in line and their wait; a narrow panel keeps what
//! fits; and a tab showing any of it redraws within seconds.

use super::channel_queue::{entry, queue_app, send_queue, zode_queue, TALL};
use super::*;
use crate::events::{
    MergeEntryView, MergeQueueView, MergeStateView, MergeStepView, RunEstimateView,
    StepEstimateView,
};
use crossterm::event::{MouseButton, MouseEventKind};

/// A screen wide enough for a running merge's progress and PR on one
/// row; the usual 140 columns leave the side panel room for less.
const WIDE: u16 = 200;

/// `secs` seconds ago, RFC 3339.
fn ago(secs: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::seconds(secs)).to_rfc3339()
}

/// `#zode`'s queue with `feat/lexer` 300 s into its run and 60 s into its
/// tests, with PR #244, two merges waiting, and an estimate measured
/// over `samples` landings: 600 s a run.
fn live_queue(samples: u32) -> MergeQueueView {
    let step = |key: &str, secs: u64| StepEstimateView {
        key: key.to_string(),
        secs,
        expected_secs: secs,
    };
    let mut queue = zode_queue();
    queue.web = Some("https://github.com/o/r".to_string());
    queue.estimate = Some(RunEstimateView {
        steps: vec![
            step("building", 240),
            step("testing", 300),
            step("landing", 60),
        ],
        run_secs: 600,
        samples,
    });
    let running = &mut queue.entries[0];
    running.started_at = Some(ago(300));
    running.pr = Some("https://github.com/o/r/pull/244".to_string());
    running.step = Some(MergeStepView {
        key: "testing".to_string(),
        label: "running tests".to_string(),
        since: ago(60),
    });
    let waiting = |id: &str, branch: &str, position: u32| MergeEntryView {
        queued_at: ago(120),
        position: Some(position),
        ..entry(id, branch, MergeStateView::Queued)
    };
    queue.entries.insert(0, waiting("q4", "feat/parser", 1));
    queue.entries.insert(0, waiting("q5", "feat/docs", 2));
    queue
}

/// The screen of `app` showing `queue`, `width` columns wide.
fn live_rows(queue: MergeQueueView, width: u16) -> (crate::App, Vec<String>) {
    let mut app = queue_app();
    send_queue(&mut app, queue);
    let rows = render_rows_sized(&mut app, width, TALL);
    (app, rows)
}

#[test]
fn test_a_running_merge_shows_its_step_progress_and_time_left_before_its_pr() {
    let (mut app, rows) = live_rows(live_queue(5), WIDE);
    let title = line_with(&rows, "lexer");
    assert!(
        rows[title + 2].contains("running tests · 5 min"),
        "{}",
        rows[title + 2]
    );
    let last = &rows[title + 3];
    assert!(
        last.contains("█████░░░░░ 50% · ~5 min left · PR #244"),
        "{last}"
    );
    let x = u16::try_from(char_column(last, "#244")).unwrap();
    let y = u16::try_from(title + 3).unwrap();
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y));
    assert_eq!(app.opened_links(), ["https://github.com/o/r/pull/244"]);
}

#[test]
fn test_the_pointer_on_a_running_merges_pr_underlines_the_pr_not_its_progress() {
    use ratatui::style::Modifier;
    let (mut app, _) = live_rows(live_queue(5), WIDE);
    let theme = test_theme();
    let draw = |app: &mut crate::App| {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(WIDE, TALL)).unwrap();
        terminal
            .draw(|frame| super::super::render(frame, app, &theme))
            .unwrap();
        terminal.backend().buffer().clone()
    };
    let buffer = draw(&mut app);
    let row = row_of(&buffer, "PR #244");
    let (pr_x, _) = find_cell(&buffer, row, "PR #244").unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (pr_x + 3, row));
    let buffer = draw(&mut app);
    let underlined = |x: u16| buffer[(x, row)].modifier.contains(Modifier::UNDERLINED);
    assert!((pr_x..pr_x + 7).all(underlined), "the PR");
    let (bar_x, _) = find_cell(&buffer, row, "█").unwrap();
    assert!(!(bar_x..pr_x - 3).any(underlined), "not the progress");
}

#[test]
fn test_a_narrow_panel_keeps_the_progress_and_the_place_in_line() {
    let (app, rows) = live_rows(live_queue(5), 140);
    let title = line_with(&rows, "lexer");
    let last = &rows[title + 3];
    assert!(last.contains("███░░░ 50% · ~5 min left"), "{last}");
    assert!(!last.contains("PR") && !last.contains('…'), "{last}");
    let next = line_with(&rows, "parser");
    assert!(
        rows[next + 2].contains("#1 in line · ~5 min wait"),
        "{}",
        rows[next + 2]
    );
    let second = line_with(&rows, "  docs");
    assert!(
        rows[second + 2].contains("#2 in line · ~15 min wait"),
        "{}",
        rows[second + 2]
    );
    drop(app);
}

#[test]
fn test_waiting_merges_say_their_place_their_wait_and_when_they_were_queued() {
    let (_, rows) = live_rows(live_queue(5), 260);
    let next = line_with(&rows, "parser");
    let said = &rows[next + 2];
    assert!(
        said.contains("#1 in line · ~5 min wait · queued 2 minutes ago"),
        "{said}"
    );
}

#[test]
fn test_before_enough_runs_are_measured_no_time_left_or_wait_is_said() {
    let (_, rows) = live_rows(live_queue(2), WIDE);
    let title = line_with(&rows, "lexer");
    assert!(
        rows[title + 3].contains("█████░░░░░ 50% · PR #244"),
        "{}",
        rows[title + 3]
    );
    assert!(!rows
        .iter()
        .any(|row| row.contains("left") || row.contains("wait")));
    assert!(rows.iter().any(|row| row.contains("#2 in line · queued")));
}

#[test]
fn test_a_tab_showing_progress_redraws_within_seconds() {
    let (app, _) = live_rows(live_queue(5), WIDE);
    let due = app.channel_queue_time_due().expect("a redraw is due");
    assert!(due <= std::time::Instant::now() + std::time::Duration::from_secs(5));
}

#[test]
fn test_a_queue_without_live_facts_reads_as_before() {
    let (_, rows) = live_rows(zode_queue(), 140);
    let title = line_with(&rows, "lexer");
    assert!(rows[title + 2].contains("testing"), "{}", rows[title + 2]);
    assert!(!rows
        .iter()
        .any(|row| row.contains('█') || row.contains("in line")));
}
