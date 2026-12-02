use super::*;

#[test]
fn test_notification_sits_under_the_right_column_leaving_the_panels_alone() {
    let mut app = app_with_model(None);
    let before = render_rows(&mut app, 120);
    app.notify_copied(4, &Ok(()));
    let rows = render_rows(&mut app, 120);

    let n = rows.len();
    assert_eq!(rows[..n - 1], before[..n - 1], "no panel is covered");
    let (_, _, chat_right) = chat_panel(&rows);
    let footer: Vec<char> = rows[n - 1].chars().collect();
    let notice: String = footer[chat_right + 1..].iter().collect();
    assert!(
        notice.trim_end().ends_with("✓ Copied 4 characters"),
        "{notice:?}"
    );
    assert_eq!(
        rows[n - 1].trim_end().chars().count(),
        119,
        "{:?}",
        rows[n - 1]
    );
    let chat_footer: String = footer[..=chat_right].iter().collect();
    assert_eq!(
        chat_footer,
        before[n - 1]
            .chars()
            .take(chat_right + 1)
            .collect::<String>(),
        "the footer stays visible"
    );
}

fn long_text() -> String {
    (0..40)
        .map(|i| format!("w{i}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn long_warning(app: &mut crate::App) {
    app.notifications
        .show(Some((long_text(), crate::app::NotificationType::Warning)));
    app.notifications.settle();
}

/// The right panel's bottom border `(row, left, right)` and the rows under
/// it, above the footer.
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

fn rows_of(buffer: &ratatui::buffer::Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

#[test]
fn test_long_notification_opens_under_the_panel_at_the_panels_width() {
    let mut app = app_with_model(None);
    long_warning(&mut app);
    let buffer = render_buffer(&mut app, 120);
    let rows = rows_of(&buffer);
    let (foot, left, right) = panel_foot(&rows);
    let band: String = rows[foot + 1]
        .chars()
        .skip(left)
        .take(right - left + 1)
        .collect();
    assert!(
        band.contains("! w0"),
        "the words start under the border: {band:?}"
    );
    assert!(!band.contains('┌'), "no card inside the column: {band}");
    let icon_at = band.chars().position(|c| c == '!').unwrap();
    assert!(
        icon_at <= 2,
        "the glyph sits on the panel's edge, not in an inset card: {band:?}"
    );
    let theme = test_theme();
    let cell = |x: usize, y: usize| &buffer[(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())];
    for y in foot + 1..rows.len() - 1 {
        for x in left..=right {
            assert_eq!(
                cell(x, y).bg,
                ratatui::style::Color::Reset,
                "the panel's own background at ({x}, {y})"
            );
            assert_ne!(cell(x, y).bg, theme.colors.surface);
        }
    }
    assert!(
        app.content_runs()
            .iter()
            .any(|run| usize::from(run.y) > foot && run.width > 3),
        "the words are content text: {:?}",
        app.content_runs()
    );
}

#[test]
fn test_the_border_rises_before_the_words_fade_in() {
    let mut app = app_with_model(None);
    let closed = render_rows(&mut app, 120);
    let (closed_foot, _, _) = panel_foot(&closed);
    app.notifications
        .show(Some((long_text(), crate::app::NotificationType::Warning)));
    app.notifications.stage();
    app.notifications
        .rewind(std::time::Duration::from_millis(120));
    let rows = render_rows(&mut app, 120);
    assert!(
        !rows.join("\n").contains("! w0"),
        "the words wait until the border has finished moving"
    );
    let (foot, _, _) = panel_foot(&rows);
    let moved = closed_foot - foot;
    assert!(
        moved > 0,
        "the bottom border has moved up: {foot} vs {closed_foot}"
    );
    let mut settled = app_with_model(None);
    long_warning(&mut settled);
    let open = render_rows(&mut settled, 120);
    let (open_foot, _, _) = panel_foot(&open);
    assert!(
        foot > open_foot,
        "partway up ({moved} rows), not the full band at {open_foot}"
    );
}

#[test]
fn test_wrapped_notification_scrolls_up_to_its_end_and_stays_until_read() {
    let mut app = app_with_model(None);
    long_warning(&mut app);
    let rows = render_rows(&mut app, 120);
    let notice = rows.join("\n");
    assert!(notice.contains("! w0 "), "{notice}");
    assert!(!notice.contains("w39"), "{notice}");

    let (_, until) = app.notifications.shown.as_ref().unwrap();
    let since = app.notifications.since.unwrap();
    assert!(
        *until > since + std::time::Duration::from_secs(5),
        "held for the scroll"
    );

    let long_ago = std::time::Instant::now() - std::time::Duration::from_secs(60);
    app.notifications.since = Some(long_ago);
    let rows = render_rows(&mut app, 120);
    let shown = rows.join("\n");
    assert!(shown.contains("w39"), "ends at the end: {shown}");
    assert!(shown.contains("! "), "the icon stays: {shown}");
    assert!(!shown.contains("w0 "), "{shown}");
}

#[test]
fn test_long_notification_scrolls_along_the_footer_without_a_right_column() {
    let mut app = app_with_model(None);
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
        *until > since + std::time::Duration::from_secs(5),
        "held for the scroll"
    );

    let long_ago = std::time::Instant::now() - std::time::Duration::from_secs(60);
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
    let mut app = app_with_model(None);
    app.panels.record_visible = false;
    app.panels.sandbox_visible = false;
    app.notify_copied(4, &Ok(()));
    let rows = render_rows(&mut app, 120);

    let footer = rows.last().unwrap();
    assert!(footer.contains("✓ Copied 4 characters"), "{footer:?}");
    assert!(footer.contains("qwen3:4b"), "the stats stay: {footer:?}");
    assert!(footer.contains("Ready"), "{footer:?}");
    assert!(footer.trim_end().ends_with("⌂ local"), "{footer:?}");
}
