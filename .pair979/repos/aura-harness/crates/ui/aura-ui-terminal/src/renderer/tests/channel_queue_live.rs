//! QUEUE live: the `IN FLIGHT` section under the list, below a rule in
//! the border's color, with a bar for
//! each merge waiting or running, a running merge's newest line on its
//! last row, `MergeLive` updates taken in between whole queues, and the
//! `LIVE` section of a running merge's detail.

use super::channel_queue::{open_entry, queue_app, queue_buffer, send_queue, zode_queue, TALL};
use super::*;
use crate::events::{
    ChannelCommand, FeedLineView, LiveUpdate, MergeLiveView, MergeQueueView, StageView, UiCommand,
};

/// Seconds since the epoch now.
fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// The four steps of a run that started `ago` seconds ago, merge (60 s
/// usually) and build (300 s) done and test (600 s) under way for 120 s,
/// land (40 s) to come.
fn steps(ago: i64) -> Vec<StageView> {
    let start = now() - ago;
    let step = |name: &str, from: Option<i64>, to: Option<i64>, usual: i64| StageView {
        stage: name.to_string(),
        said: Some(format!("{name}: doing it")),
        started: from.map(|from| start + from),
        ended: to.map(|to| start + to),
        passed: to.map(|_| true),
        usual: Some(usual),
    };
    vec![
        step("merge", Some(0), Some(60), 60),
        step("build", Some(60), Some(360), 300),
        step("test", Some(360), None, 600),
        step("land", None, None, 40),
    ]
}

/// `#zode`'s queue with its running `q3` (feat/lexer) followed live, 8
/// minutes in, and `q9` (feat/tokens) waiting next.
fn live_queue() -> MergeQueueView {
    let mut queue = zode_queue();
    let mut waiting = queue.entries[0].clone();
    waiting.id = "q9".to_string();
    waiting.branch = "feat/tokens".to_string();
    waiting.state = crate::events::MergeStateView::Queued;
    queue.entries.insert(0, waiting);
    queue.live = vec![
        MergeLiveView {
            id: "q3".to_string(),
            running: true,
            started: Some(now() - 480),
            stages: steps(480),
            tests: Some((812, 2115)),
            heard: Some(now()),
            ..MergeLiveView::default()
        },
        MergeLiveView {
            id: "q9".to_string(),
            place: Some(1),
            starts: Some(now() + 9 * 60),
            stages: Vec::new(),
            ..MergeLiveView::default()
        },
    ];
    queue
}

#[test]
fn test_in_flight_lists_each_merge_with_its_bar_time_and_place() {
    let theme = test_theme();
    let lines = crate::renderer::channel_queue::in_flight::section_lines(
        &live_queue(),
        70,
        &theme,
        (now(), 20),
        None,
    );
    let rows: Vec<String> = lines.iter().map(ToString::to_string).collect();
    assert!(
        rows[0].contains("IN FLIGHT  1 testing · 1 waiting"),
        "{rows:#?}"
    );
    let lexer = line_with(&rows, "lexer");
    assert!(rows[lexer].contains('◐'), "{}", rows[lexer]);
    assert!(
        rows[lexer].contains("8 min · ~8 min left"),
        "{}",
        rows[lexer]
    );
    assert!(rows[lexer + 1].contains("test"), "{}", rows[lexer + 1]);
    assert!(
        rows[lexer + 1].contains("812/2115 tests"),
        "{}",
        rows[lexer + 1]
    );
    assert!(rows[lexer + 1].contains('█'), "a bar partly full");
    let tokens = line_with(&rows, "tokens");
    assert!(rows[tokens].contains("#1 in line"), "{}", rows[tokens]);
    assert!(rows[tokens + 1].contains("waiting"), "{}", rows[tokens + 1]);
    assert!(
        rows[tokens + 1].contains("starts in ~9 min"),
        "{}",
        rows[tokens + 1]
    );
    assert!(!rows[tokens + 1].contains('█'), "an empty bar");

    // Too little room for both: the heading, one merge and the rest said.
    let cut = crate::renderer::channel_queue::in_flight::section_lines(
        &live_queue(),
        70,
        &theme,
        (now(), 4),
        None,
    );
    let cut: Vec<String> = cut.iter().map(ToString::to_string).collect();
    assert_eq!(cut.len(), 4, "{cut:#?}");
    assert!(cut[3].contains("and 1 more"), "{cut:#?}");
}

#[test]
fn test_in_flight_is_pinned_under_the_list() {
    let mut app = queue_app();
    send_queue(&mut app, live_queue());
    let rows = render_rows_sized(&mut app, 140, TALL);
    let heading = line_with(&rows, "IN FLIGHT");
    let newest = line_with(&rows, "tokens");
    assert!(newest < heading, "the list above it");
    let running = rows.iter().rposition(|row| row.contains("lexer")).unwrap();
    assert_eq!(running, heading + 1, "the running merge first under it");
    assert!(rows[running + 1].contains("test"), "{}", rows[running + 1]);
}

#[test]
fn test_a_live_line_reaches_the_running_merges_last_row_without_a_whole_queue() {
    let mut app = queue_app();
    send_queue(&mut app, live_queue());
    app.process_command(UiCommand::Channel(ChannelCommand::MergeLive {
        channel_id: "c1".to_string(),
        entry_id: "q3".to_string(),
        update: LiveUpdate::Line(FeedLineView {
            at: now(),
            text: "FAIL: lexer::tokens".to_string(),
            ..FeedLineView::default()
        }),
    }));
    let live = &app.open_channel_queue().unwrap().live[0];
    assert_eq!(
        live.lines[0].stage.as_deref(),
        Some("test"),
        "said in the test"
    );
    let rows = render_rows_sized(&mut app, 140, TALL);
    let top = line_with(&rows, "lexer");
    assert!(
        rows[top + 3].contains("FAIL: lexer::tokens"),
        "{}",
        rows[top + 3]
    );
    // An update for a merge no longer followed changes nothing.
    app.process_command(UiCommand::Channel(ChannelCommand::MergeLive {
        channel_id: "c1".to_string(),
        entry_id: "q1".to_string(),
        update: LiveUpdate::Status("compiling".to_string()),
    }));
    assert_eq!(app.open_channel_queue().unwrap().live.len(), 2);
}

#[test]
fn test_a_running_merges_detail_streams_its_steps_and_lines() {
    let mut app = queue_app();
    let mut queue = live_queue();
    queue.live[0].lines = vec![FeedLineView {
        at: now() - 100,
        text: "harness: testing with nextest".to_string(),
        stage: Some("test".to_string()),
        ..FeedLineView::default()
    }];
    queue.live[0].status = Some("compiling aura-app".to_string());
    send_queue(&mut app, queue);
    open_entry(&mut app, "lexer");
    let rows = render_rows_sized(&mut app, 140, TALL);
    let live = line_with(&rows, "LIVE");
    let test = line_with(&rows, "◐ test");
    let line = line_with(&rows, "harness: testing with");
    let now_line = line_with(&rows, "812/2115 tests ·");
    let land = line_with(&rows, "○ land");
    assert!(
        live < test && test < line && line < land && land < now_line,
        "{rows:#?}"
    );
    assert!(
        rows[line_with(&rows, "● build")].contains("5 min"),
        "it took"
    );
}

/// `live_queue` with `q3` last heard `ago` seconds back, its test step
/// usually a minute when `overrun`, so the two minutes it has run are
/// past half again that.
fn silent_queue(ago: i64, overrun: bool) -> MergeQueueView {
    let mut queue = live_queue();
    queue.live[0].heard = Some(now() - ago);
    if overrun {
        queue.live[0].stages[2].usual = Some(60);
    }
    queue
}

#[test]
fn test_a_silent_merge_reads_quiet_then_stuck_once_its_step_overruns() {
    let theme = test_theme();
    let rows_heard = |ago: i64, overrun: bool| -> Vec<String> {
        let queue = silent_queue(ago, overrun);
        crate::renderer::channel_queue::in_flight::section_lines(
            &queue,
            70,
            &theme,
            (now(), 20),
            None,
        )
        .iter()
        .map(ToString::to_string)
        .collect()
    };
    let quiet = rows_heard(4 * 60, true);
    let lexer = line_with(&quiet, "lexer");
    assert!(
        quiet[lexer].contains("8 min · quiet 4 min"),
        "{}",
        quiet[lexer]
    );
    assert!(quiet[lexer].contains('◐'), "still busy");
    let on_time = rows_heard(12 * 60 + 5, false);
    let lexer = line_with(&on_time, "lexer");
    assert!(
        on_time[lexer].contains("quiet 12 min") && on_time[lexer].contains('◐'),
        "the step is within its usual time: {}",
        on_time[lexer]
    );
    let stuck = rows_heard(12 * 60 + 5, true);
    let lexer = line_with(&stuck, "lexer");
    assert!(
        stuck[lexer].contains("no word for 12 min"),
        "{}",
        stuck[lexer]
    );
    assert!(!stuck[lexer].contains('◐'), "no longer drawn busy");

    let mut app = queue_app();
    send_queue(&mut app, silent_queue(12 * 60 + 5, true));
    open_entry(&mut app, "lexer");
    let rows = render_rows_sized(&mut app, 140, TALL);
    let warning = line_with(&rows, "No word for 12 min");
    assert_eq!(warning, line_with(&rows, "LIVE") + 1, "{rows:#?}");
}

#[test]
fn test_a_running_merges_detail_says_where_and_when_it_was_last_heard() {
    let mut app = queue_app();
    let mut queue = live_queue();
    let running = queue.entries.iter_mut().find(|e| e.id == "q3").unwrap();
    running.tested_on = Some("aura-queue-8ca3".to_string());
    queue.live[0].heard = Some(now() - 40);
    queue.runner_heard = Some(now() - 4 * 60);
    send_queue(&mut app, queue);
    open_entry(&mut app, "lexer");
    let rows = render_rows_sized(&mut app, 140, TALL);
    assert!(rows[line_with(&rows, "Where")].contains("aura-queue-8ca3"));
    // The view reads the clock again as it draws, so a second may tick
    // between setting `heard` and drawing it.
    let heard = &rows[line_with(&rows, "Heard ")];
    assert!(
        ["40 s ago", "41 s ago", "42 s ago"]
            .iter()
            .any(|ago| heard.contains(ago)),
        "{rows:#?}"
    );
    let runner = line_with(&rows, "Runner");
    assert!(rows[runner].contains("seen 4 min ago"), "{}", rows[runner]);
}

/// The symbol at (`x`, `y`) of `buffer`.
fn symbol(buffer: &ratatui::buffer::Buffer, x: u16, y: u16) -> &str {
    buffer[(x, y)].symbol()
}

/// The row of the `IN FLIGHT` heading on `buffer` and the columns of the
/// side borders of its panel, found by the joints of the rule above it.
fn in_flight_rule(buffer: &ratatui::buffer::Buffer) -> (u16, (u16, u16)) {
    let heading = row_of(buffer, "IN FLIGHT");
    let (x, _) = find_cell(buffer, heading, "IN FLIGHT").unwrap();
    let rule = heading - 1;
    let left = (0..x).rev().find(|&c| symbol(buffer, c, rule) == "├");
    let right = (x..buffer.area.width).find(|&c| symbol(buffer, c, rule) == "┤");
    let columns = left.zip(right).expect("the rule joins both side borders");
    (heading, columns)
}

/// The rows of `buffer` that are a rule across the inside of the panel
/// whose side borders are the `columns`.
fn ruled_rows(buffer: &ratatui::buffer::Buffer, (left, right): (u16, u16)) -> Vec<u16> {
    (0..buffer.area.height)
        .filter(|&y| (left + 1..right).all(|x| symbol(buffer, x, y) == "─"))
        .collect()
}

#[test]
fn test_in_flight_has_a_rule_in_the_border_color_joined_to_the_sides() {
    let theme = test_theme();
    let mut app = queue_app();
    send_queue(&mut app, live_queue());
    let buffer = queue_buffer(&mut app, &theme);
    let (heading, (left, right)) = in_flight_rule(&buffer);
    let rule = heading - 1;
    for x in left..=right {
        assert_eq!(
            buffer[(x, rule)].fg,
            theme.colors.faint,
            "({x}, {rule}) in the border's color"
        );
    }
    assert!((left + 1..right).all(|x| symbol(&buffer, x, rule) == "─"));
    assert_eq!(symbol(&buffer, left, heading), "│", "on the side border");
    assert_eq!(symbol(&buffer, right, heading), "│", "on the side border");
}

#[test]
fn test_in_flight_keeps_its_rule_without_joints_with_the_side_borders_off() {
    use crate::{BorderPanel, PanelBorders};
    let mut app = queue_app();
    send_queue(&mut app, live_queue());
    let (_, (left, right)) = in_flight_rule(&queue_buffer(&mut app, &test_theme()));
    let off = Theme::cyber().with_borders(PanelBorders::all(true).with(BorderPanel::Side, false));
    let buffer = queue_buffer(&mut app, &off);
    let rule = row_of(&buffer, "IN FLIGHT") - 1;
    assert!(
        (left + 1..right).all(|x| symbol(&buffer, x, rule) == "─"),
        "the rule stays"
    );
    assert_eq!(symbol(&buffer, left, rule), " ", "no joint");
    assert_eq!(symbol(&buffer, right, rule), " ", "no joint");
}

#[test]
fn test_no_rule_is_left_when_nothing_is_in_flight() {
    let theme = test_theme();
    let mut app = queue_app();
    send_queue(&mut app, live_queue());
    let shown = queue_buffer(&mut app, &theme);
    let (heading, columns) = in_flight_rule(&shown);
    let mut idle = live_queue();
    idle.live.clear();
    send_queue(&mut app, idle);
    let hidden = queue_buffer(&mut app, &theme);
    assert!(
        (0..hidden.area.height).all(|y| find_cell(&hidden, y, "IN FLIGHT").is_none()),
        "the section is gone"
    );
    let mut expected = ruled_rows(&hidden, columns);
    expected.push(heading - 1);
    expected.sort_unstable();
    assert_eq!(ruled_rows(&shown, columns), expected);
}
