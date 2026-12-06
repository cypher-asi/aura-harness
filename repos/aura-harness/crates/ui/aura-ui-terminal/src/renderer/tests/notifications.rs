use super::*;
use crate::app::NotificationType;
use std::time::{Duration, Instant};

/// An app whose FILES tab never says it is loading: its wait for the tree
/// runs on the real clock, so a frame drawn late on a loaded machine would
/// show "Loading files…" where the frame before it showed nothing.
fn held_app() -> crate::App {
    let mut app = app_with_model(None);
    app.hold_loading_waits();
    app
}

fn long_text() -> String {
    (0..40)
        .map(|i| format!("w{i}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn long_warning(app: &mut crate::App) {
    app.notifications
        .show(Some((long_text(), NotificationType::Warning)));
    app.notifications.settle();
}

/// Post the long warning and draw the frame that starts its border
/// moving, then time the next frame a quarter of the move later: it draws
/// the border partway up however long the test takes.
fn partway_up(app: &mut crate::App) {
    let start = Instant::now();
    app.set_frame_time(Some(start));
    app.notifications
        .show(Some((long_text(), NotificationType::Warning)));
    render_rows(app, 120);
    app.set_frame_time(Some(start + Duration::from_millis(50)));
}

fn rows_of(buffer: &ratatui::buffer::Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

fn char_at(row: &str, x: usize) -> char {
    row.chars().nth(x).unwrap_or(' ')
}

/// The lowest right panel's bottom border `(row, left, right)`, above
/// the footer.
fn panel_foot(rows: &[String]) -> (usize, usize, usize) {
    let (_, _, chat_right) = chat_panel(rows);
    let foot = (0..rows.len() - 1)
        .rev()
        .find(|&y| {
            let chars: Vec<char> = rows[y].chars().collect();
            chars.iter().skip(chat_right + 1).any(|&c| c == '└')
        })
        .expect("panel bottom border");
    let chars: Vec<char> = rows[foot].chars().collect();
    let left = (chat_right + 1..chars.len())
        .find(|&x| chars[x] == '└')
        .unwrap();
    let right = chars.iter().rposition(|&c| c == '┘').unwrap();
    (foot, left, right)
}

/// The rows of the panel's raised border and of the notice box's top,
/// for a panel whose own bottom border is at `foot`, from column `left`.
fn notice_box(rows: &[String], (foot, left): (usize, usize)) -> (usize, usize) {
    assert_eq!(
        char_at(&rows[foot], left),
        '└',
        "the box ends on the panel's own bottom row:\n{}",
        rows.join("\n")
    );
    let top = (0..foot)
        .rev()
        .find(|&y| char_at(&rows[y], left) == '┌')
        .expect("the box's top border");
    assert_eq!(
        char_at(&rows[top - 1], left),
        '└',
        "the panel's bottom border, raised over the box"
    );
    (top - 1, top)
}

#[test]
fn test_a_notice_opens_its_own_box_and_leaves_the_rows_above_alone() {
    let mut app = held_app();
    let before = render_rows(&mut app, 120);
    let (foot, left, right) = panel_foot(&before);
    app.notify_copied(4, &Ok(()));
    app.notifications.settle();
    let buffer = render_buffer(&mut app, 120);
    let rows = rows_of(&buffer);
    let (raised, top) = notice_box(&rows, (foot, left));

    assert_eq!(rows[..raised], before[..raised], "nothing above moves");
    let n = rows.len();
    assert_eq!(rows[n - 1], before[n - 1], "the footer stays as it was");
    let span = |y: usize| -> String { rows[y].chars().skip(left).take(right - left + 1).collect() };
    let rule = "─".repeat(right - left - 1);
    assert_eq!(span(raised), format!("└{rule}┘"));
    assert_eq!(span(top), format!("┌{rule}┐"), "the panel's width");
    assert_eq!(top + 2, foot, "one line of words between the borders");
    let words = span(top + 1);
    assert!(words.starts_with("│ ✓ Copied 4 characters"), "{words:?}");
    assert!(words.ends_with('│'), "{words:?}");
    for y in raised..=foot {
        let beside = |rows: &[String]| rows[y].chars().take(left).collect::<String>();
        assert_eq!(beside(&rows), beside(&before), "the chat column stays");
        for x in left..=right {
            let cell = &buffer[(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())];
            assert_eq!(
                cell.bg,
                ratatui::style::Color::Reset,
                "the panel's own background at ({x}, {y})"
            );
        }
    }
    assert!(
        app.content_runs()
            .iter()
            .any(|run| usize::from(run.y) == top + 1 && run.width >= 19),
        "the words are content text: {:?}",
        app.content_runs()
    );
}

#[test]
fn test_a_long_notice_wraps_in_its_box_under_the_panels_rows() {
    let mut app = held_app();
    let before = render_rows(&mut app, 120);
    let (foot, left, right) = panel_foot(&before);
    long_warning(&mut app);
    let rows = render_rows(&mut app, 120);
    let (raised, top) = notice_box(&rows, (foot, left));
    assert_eq!(rows[..raised], before[..raised], "nothing above moves");
    let span = |y: usize| -> String { rows[y].chars().skip(left).take(right - left + 1).collect() };
    assert!(
        span(top + 1).starts_with("│ ! w0 w1"),
        "{:?}",
        span(top + 1)
    );
    assert!(
        span(top + 2).starts_with("│   w"),
        "the next line under the words: {:?}",
        span(top + 2)
    );
    let body_top = (0..raised)
        .rev()
        .find(|&y| matches!(char_at(&rows[y], left), '┌' | '├'))
        .expect("the panel's body");
    assert!(raised > body_top + 1, "the panel keeps rows above the box");
}

#[test]
fn test_the_border_rises_over_the_rows_without_moving_them() {
    let mut app = held_app();
    let before = render_rows(&mut app, 120);
    let (foot, left, right) = panel_foot(&before);
    partway_up(&mut app);
    let rows = render_rows(&mut app, 120);
    let raised = (0..foot)
        .rev()
        .find(|&y| char_at(&rows[y], left) == '└')
        .expect("the raised border");
    assert_eq!(rows[..raised], before[..raised], "the rows above stay put");
    for (y, line) in (raised + 1..).zip(&rows[raised + 1..=foot]) {
        let span: String = line.chars().skip(left).take(right - left + 1).collect();
        assert!(
            span.trim().is_empty(),
            "no box until the border is up, row {y}: {span:?}"
        );
    }

    let mut settled = held_app();
    long_warning(&mut settled);
    let open = render_rows(&mut settled, 120);
    let (open_raised, _) = notice_box(&open, (foot, left));
    assert!(
        open_raised < raised,
        "partway up at row {raised}, the open box's border at {open_raised}"
    );
}

#[test]
fn test_a_front_end_drawing_by_the_pixel_gets_the_border_between_rows() {
    let mut app = held_app();
    app.set_host_chrome(true);
    render_rows(&mut app, 120);
    partway_up(&mut app);
    let rows = render_rows(&mut app, 120);
    let lift = *app.notice_lift().expect("the border is between two rows");
    assert!(lift.up > 0.0 && lift.up < 1.0, "{lift:?}");
    let (row, left) = (usize::from(lift.row), usize::from(lift.x));
    let right = left + usize::from(lift.width) - 1;
    assert_eq!(
        (char_at(&rows[row], left), char_at(&rows[row], right)),
        ('└', '┘'),
        "the grid has it on the last row it passed"
    );
    let notice = app.areas.notice.expect("the band is open");
    assert_eq!((notice.y, notice.bottom() - 1), (lift.row, lift.bottom));
    for line in &rows[row + 1..=usize::from(lift.bottom)] {
        let span: String = line
            .chars()
            .skip(left)
            .take(usize::from(lift.width))
            .collect();
        assert!(span.trim().is_empty(), "only background under it: {span:?}");
    }

    app.notifications.settle();
    render_rows(&mut app, 120);
    assert!(
        app.notice_lift().is_none(),
        "at rest the border is on a row"
    );
}

#[test]
fn test_a_card_over_the_moving_border_keeps_it_on_its_row() {
    let mut app = held_app();
    app.set_host_chrome(true);
    render_rows(&mut app, 120);
    partway_up(&mut app);
    let frame = render_buffer(&mut app, 120);
    let lift = *app.notice_lift().expect("the border is between two rows");
    assert!(lift.row < lift.bottom, "{lift:?}");
    let mut covered = |at: (u16, u16)| {
        let mut buffer = frame.clone();
        buffer[at].set_bg(ratatui::style::Color::Blue);
        app.notifications.lifted = Some(lift);
        super::super::hud::drop_covered_lift(&buffer, &mut app);
        app.notice_lift().is_none()
    };
    assert!(covered((lift.x + 3, lift.row - 1)), "the row it rises into");
    assert!(covered((lift.x + 3, lift.row)), "the border's row");
    assert!(covered((lift.x + 3, lift.bottom)), "a row under it");
    assert!(!covered((lift.x + 3, lift.row - 2)), "a row clear of it");
}

#[test]
fn test_a_notice_over_a_tall_list_covers_every_cell_of_it() {
    let dir = tempfile::tempdir().unwrap();
    for n in 0..30 {
        std::fs::write(dir.path().join(format!("file{n:02}.txt")), "").unwrap();
    }
    let mut app = held_app();
    app.process_command(crate::events::UiCommand::SetSandboxRoot(
        dir.path().to_path_buf(),
    ));
    app.set_list_pitch(crate::app::ListPitch { cell: 18, gap: 9 });
    long_warning(&mut app);
    render_rows(&mut app, 120);
    let notice = app.areas.notice.expect("the notice is up");
    let bands = app.list_bands();
    let band = bands
        .iter()
        .find(|band| band.rows.contains(&notice.y) && band.columns.contains(&notice.x))
        .expect("the panel's list is drawn tall");
    for y in notice.y..notice.bottom().min(band.rows.end) {
        for x in notice.x..notice.right() {
            assert!(band.is_covered(x, y), "({x}, {y}) is under the notice");
        }
    }
    assert!(
        !band.is_covered(notice.x, notice.y - 1),
        "the row above it is the list's"
    );
}

#[test]
fn test_wrapped_notification_scrolls_up_to_its_end_and_stays_until_read() {
    let mut app = held_app();
    long_warning(&mut app);
    let rows = render_rows(&mut app, 120);
    let notice = rows.join("\n");
    assert!(notice.contains("! w0 "), "{notice}");
    assert!(!notice.contains("w39"), "{notice}");

    let (_, until) = app.notifications.shown.as_ref().unwrap();
    let since = app.notifications.since.unwrap();
    assert!(
        *until > since + Duration::from_secs(5),
        "held for the scroll"
    );

    let long_ago = Instant::now() - Duration::from_secs(60);
    app.notifications.since = Some(long_ago);
    let rows = render_rows(&mut app, 120);
    let shown = rows.join("\n");
    assert!(shown.contains("w39"), "ends at the end: {shown}");
    assert!(shown.contains("! "), "the icon stays: {shown}");
    assert!(!shown.contains("w0 "), "{shown}");
}

#[test]
fn test_long_notification_scrolls_along_the_footer_without_a_right_column() {
    let mut app = held_app();
    app.panels.record_visible = false;
    app.panels.sandbox_visible = false;
    long_warning(&mut app);
    let rows = render_rows(&mut app, 120);
    let last = rows.last().unwrap();
    assert!(last.contains("! w0 w1 w2"), "starts at the start: {last:?}");
    assert!(!last.contains("w39"), "{last:?}");

    let (_, until) = app.notifications.shown.as_ref().unwrap();
    let since = app.notifications.since.unwrap();
    assert!(
        *until > since + Duration::from_secs(5),
        "held for the scroll"
    );

    let long_ago = Instant::now() - Duration::from_secs(60);
    app.notifications.since = Some(long_ago);
    let rows = render_rows(&mut app, 120);
    let last = rows.last().unwrap();
    assert!(
        last.contains("w38 w39  ● Ready"),
        "ends at the end: {last:?}"
    );
    assert!(last.contains("! "), "the icon stays: {last:?}");
    assert!(!last.contains("w0 "), "{last:?}");
}

#[test]
fn test_notification_uses_the_footer_gap_without_a_right_column() {
    let mut app = held_app();
    app.panels.record_visible = false;
    app.panels.sandbox_visible = false;
    app.notify_copied(4, &Ok(()));
    let rows = render_rows(&mut app, 120);

    let footer = rows.last().unwrap();
    assert!(footer.contains("✓ Copied 4 characters"), "{footer:?}");
    assert!(footer.contains("qwen3:4b"), "the stats stay: {footer:?}");
    assert!(footer.contains("Ready"), "{footer:?}");
    assert!(footer.trim_end().ends_with("💻  local"), "{footer:?}");
}
