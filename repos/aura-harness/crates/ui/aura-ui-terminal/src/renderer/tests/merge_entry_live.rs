//! A running merge's output in the panel over the chat: long lines wrap
//! at words and paths under their own text, the footer counts lines,
//! the panel follows the output once at its bottom, and opening it again
//! doesn't add the log a second time.

use super::channel_queue::{queue_app, send_queue, zode_queue, TALL};
use super::*;
use crate::events::{ChannelCommand, MergeLiveView, RunOutput, UiCommand};

const RUNNING: &str =
    "     Running unittests src/lib.rs (/home/boxd/aura-queue/work/target/debug/deps/aura_exec_tools-e12e92ecc2c1808c)";
const TEST: &str = "test tree::a_combination_failing_at_the_root_lands_the_group_before_the_one_that_breaks_it ... ok";

/// `#zode` with `q3` (feat/lexer) under test, shown in full over the chat.
fn running_app() -> crate::App {
    let mut app = queue_app();
    let mut queue = zode_queue();
    for entry in &mut queue.entries {
        entry.started_at = Some("2024-11-27T20:40:00Z".to_string());
    }
    queue.live = vec![MergeLiveView {
        id: "q3".to_string(),
        running: true,
        started: Some(chrono::Utc::now().timestamp() - 60),
        heard: Some(chrono::Utc::now().timestamp()),
        ..MergeLiveView::default()
    }];
    send_queue(&mut app, queue);
    app.open_merge_entry("q3");
    app
}

fn send(app: &mut crate::App, text: &str, restart: bool) {
    app.process_command(UiCommand::Channel(ChannelCommand::MergeRunnerOutput {
        channel_id: "c1".to_string(),
        entry_id: "q3".to_string(),
        output: RunOutput {
            attempt: 1,
            text: text.to_string(),
            path: Some("/work/logs/q3-1.log".to_string()),
            restart,
            ..RunOutput::default()
        },
    }));
}

fn numbered(from: usize, count: usize) -> String {
    (from..from + count)
        .map(|n| format!("line {n}\n"))
        .collect()
}

/// The footer's `first-last/total`.
fn counter(rows: &[String]) -> (usize, usize, usize) {
    let parse = |token: &str| {
        let (range, total) = token.split_once('/')?;
        let (first, last) = range.split_once('-')?;
        Some((first.parse().ok()?, last.parse().ok()?, total.parse().ok()?))
    };
    rows.iter()
        .flat_map(|row| row.split(|c: char| c.is_whitespace() || c == '─'))
        .find_map(parse)
        .unwrap_or_else(|| panic!("no counter in:\n{}", rows.join("\n")))
}

/// The column of the first character that isn't a space at or after
/// column `from` of `row`.
fn text_column(row: &str, from: usize) -> usize {
    from + row.chars().skip(from).take_while(|c| *c == ' ').count()
}

/// The blank rows the panel's output ends on, as the chat's end does,
/// for its body as last drawn.
fn least_runway(app: &crate::App) -> usize {
    let body = app.areas.chat_rows.expect("the panel is drawn");
    crate::app::least_runway(usize::from(body.height))
}

#[test]
fn test_long_output_lines_wrap_under_their_own_text() {
    let mut app = running_app();
    send(&mut app, &format!("{RUNNING}\n  {TEST}\n"), true);
    let rows = render_rows_sized(&mut app, 140, TALL);

    let running = line_with(&rows, "Running unittests");
    let text = char_column(&rows[running], "Running");
    let heading = line_with(&rows, "OUTPUT  full log");
    let lead = char_column(&rows[heading], "OUTPUT");
    let next = &rows[running + 1];
    assert_eq!(
        text_column(next, lead),
        text,
        "{next:?} under {:?}",
        rows[running]
    );
    let first_row: String = rows[running]
        .chars()
        .skip(text)
        .take_while(|c| *c != '│')
        .collect();
    assert!(
        first_row.trim_end().ends_with('/'),
        "breaks after a separator: {first_row:?}"
    );

    let test = line_with(&rows, "test tree::");
    let text = char_column(&rows[test], "test tree::");
    let mut row = test + 1;
    while !rows[row - 1].contains("... ok") {
        assert_eq!(text_column(&rows[row], lead), text, "{:?}", rows[row]);
        row += 1;
    }
    assert!(rows[row - 1].contains(" ok"), "`ok` stays with its words");
}

#[test]
fn test_the_footer_counts_lines_whatever_the_width() {
    let mut app = running_app();
    send(&mut app, &format!("{RUNNING}\n{TEST}\n"), true);
    let (first, _, total) = counter(&render_rows_sized(&mut app, 140, TALL));
    assert_eq!(first, 1);
    send(&mut app, &numbered(0, 10), false);
    let (_, _, grown) = counter(&render_rows_sized(&mut app, 140, TALL));
    assert_eq!(grown, total + 10, "a wrapped line counts once");
    let (_, _, narrow) = counter(&render_rows_sized(&mut app, 100, TALL));
    assert_eq!(narrow, grown);
}

#[test]
fn test_the_panel_follows_output_at_its_bottom_and_stays_put_scrolled_up() {
    let mut app = running_app();
    send(&mut app, &numbered(0, 200), true);
    let rows = render_rows_sized(&mut app, 140, TALL);
    line_with(&rows, "RUNNING  q3abc1");
    assert!(
        !rows.iter().any(|row| row.contains("line 199")),
        "opens at its top"
    );

    app.scroll_detail_down(usize::MAX);
    render_rows_sized(&mut app, 140, TALL);
    send(&mut app, &numbered(200, 50), false);
    let rows = render_rows_sized(&mut app, 140, TALL);
    line_with(&rows, "line 249");
    let (_, last, total) = counter(&rows);
    assert_eq!(last, total, "at its bottom, the runway not counted");

    // Up past the runway, 5 lines of output under the view.
    let runway = least_runway(&app);
    app.scroll_detail_up(runway + 5);
    render_rows_sized(&mut app, 140, TALL);
    send(&mut app, &numbered(250, 10), false);
    let rows = render_rows_sized(&mut app, 140, TALL);
    assert!(
        !rows.iter().any(|row| row.contains("line 259")),
        "stays put"
    );
    line_with(&rows, "15 more below, End follows");

    app.scroll_detail_down(usize::MAX);
    send(&mut app, &numbered(260, 1), false);
    let rows = render_rows_sized(&mut app, 140, TALL);
    line_with(&rows, "line 260");
}

#[test]
fn test_following_ends_on_the_chats_runway_and_scrolled_up_runs_to_the_edge() {
    let mut app = running_app();
    send(&mut app, &numbered(0, 200), true);
    render_rows_sized(&mut app, 140, TALL);
    app.scroll_detail_down(usize::MAX);
    let body = render_detail_body(&mut app, 140, TALL);
    let runway = least_runway(&app);
    assert!(runway > 0);
    let shown = body.join("\n");
    assert_eq!(
        blank_rows_under(&body),
        runway,
        "a gap as the chat's:\n{shown}"
    );
    assert!(
        body[body.len() - 1 - runway].ends_with("line 199"),
        "{shown}"
    );

    send(&mut app, &numbered(200, 7), false);
    let body = render_detail_body(&mut app, 140, TALL);
    let shown = body.join("\n");
    assert_eq!(
        blank_rows_under(&body),
        runway,
        "follows to the end:\n{shown}"
    );
    assert!(
        body[body.len() - 1 - runway].ends_with("line 206"),
        "{shown}"
    );

    app.scroll_detail_up(runway + 3);
    let body = render_detail_body(&mut app, 140, TALL);
    let shown = body.join("\n");
    assert_eq!(blank_rows_under(&body), 0, "full bleed:\n{shown}");
    assert!(body.iter().all(|row| !row.is_empty()), "{shown}");
    assert!(body[body.len() - 1].ends_with("line 203"), "{shown}");
}

#[test]
fn test_opening_the_panel_again_does_not_add_the_log_twice() {
    let mut app = running_app();
    send(&mut app, &numbered(0, 30), true);
    let (_, _, total) = counter(&render_rows_sized(&mut app, 140, TALL));
    app.close_detail();
    app.open_merge_entry("q3");
    // The new watch sends the log from its start again.
    send(&mut app, &numbered(0, 31), true);
    let (_, _, again) = counter(&render_rows_sized(&mut app, 140, TALL));
    assert_eq!(again, total + 1);
}
