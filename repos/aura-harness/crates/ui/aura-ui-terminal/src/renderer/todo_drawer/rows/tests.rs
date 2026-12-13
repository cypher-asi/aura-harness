use super::super::super::plans::marker_color;
use super::super::super::text::display_width;
use super::item::short_duration;
use super::*;
use crate::app::TodoAgent;
use crate::components::{content_text, MAX_NAME_ROWS};
use ratatui::style::Modifier;
use std::time::Duration;

fn todo(state: TodoState) -> TodoView {
    TodoView {
        id: None,
        content: "Fix the redirect".to_string(),
        state,
        assignee: Some("FEN6".to_string()),
        task: None,
        blocked_by: None,
        ready: false,
        // A completed item here is a proved one; a test of a closed one clears it.
        proof: (state == TodoState::Completed).then(|| crate::events::TodoProof::Reported {
            pushed: Some(Vec::new()),
        }),
    }
}

fn agent(working: Option<bool>, secs: Option<u64>) -> TodoAgent {
    TodoAgent {
        label: "FEN6".to_string(),
        working,
        running_for: secs.map(Duration::from_secs),
    }
}

fn texts(lines: &[Line<'_>]) -> Vec<String> {
    lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|s| &*s.content)
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

fn glyph_span<'a>(line: &'a Line<'a>) -> &'a ratatui::text::Span<'a> {
    line.spans
        .iter()
        .find(|span| !span.content.trim().is_empty())
        .expect("a mark")
}

#[test]
fn a_short_item_takes_two_rows_its_text_then_its_agent_and_status() {
    let theme = Theme::default();
    let busy = agent(Some(true), Some(250));
    let lines = item_lines(
        &todo(TodoState::InProgress),
        Some(&busy),
        (60, false),
        &theme,
    );
    assert_eq!(
        texts(&lines),
        [" ◐  Fix the redirect", "    FEN6 · working 4m"]
    );
    let idle = agent(Some(false), None);
    let lines = item_lines(&todo(TodoState::Pending), Some(&idle), (60, false), &theme);
    assert_eq!(texts(&lines), [" ●  Fix the redirect", "    FEN6 · idle"]);
    let unlisted = agent(None, None);
    let lines = item_lines(
        &todo(TodoState::Pending),
        Some(&unlisted),
        (60, false),
        &theme,
    );
    assert_eq!(texts(&lines)[1], "    FEN6");
}

#[test]
fn an_item_given_to_no_agent_says_its_state() {
    let theme = Theme::default();
    let doing = item_lines(&todo(TodoState::InProgress), None, (60, false), &theme);
    assert_eq!(texts(&doing)[1], "    In progress");
    let waiting = item_lines(&todo(TodoState::Pending), None, (60, false), &theme);
    assert_eq!(texts(&waiting)[1], "    Pending");
    let ready = TodoView {
        blocked_by: None,
        ready: true,
        ..todo(TodoState::Pending)
    };
    let ready = item_lines(&ready, None, (60, false), &theme);
    assert_eq!(texts(&ready)[1], "    Ready to start");
}

#[test]
fn a_user_wait_keeps_its_reason_and_replaces_open_progress_only() {
    let theme = Theme::default();
    let busy = agent(Some(true), Some(250));
    for (state, expected, assigned) in [
        (TodoState::Pending, "Waiting on user", "Waiting on user"),
        (TodoState::InProgress, "Waiting on user", "Waiting on user"),
        (TodoState::Completed, "Done", "done"),
        (TodoState::Closed, "Closed", "closed"),
        (TodoState::Cancelled, "Cancelled", "cancelled"),
    ] {
        let mut item = todo(state);
        item.content = TodoView::needs_you_content(&item.content, "approve it");
        let alone = texts(&item_lines(&item, None, (64, false), &theme));
        assert!(alone[0].ends_with("Fix the redirect (needs you: approve it)"));
        assert_eq!(alone[1].trim(), expected);
        let rows = texts(&item_lines(&item, Some(&busy), (64, false), &theme));
        assert_eq!(rows[1].trim(), format!("FEN6 · {assigned}"));
    }
}

#[test]
fn nothing_is_bold_and_only_the_marker_has_the_state_color() {
    let theme = Theme::default();
    let colors = &theme.colors;
    let busy = agent(Some(true), Some(5));
    for state in [TodoState::Pending, TodoState::InProgress] {
        let lines = item_lines(&todo(state), Some(&busy), (60, false), &theme);
        let [text, detail] = &lines[..] else {
            panic!("{:?}", texts(&lines));
        };
        let mut spans = text.spans.iter().chain(&detail.spans);
        assert!(spans.all(|s| !s.style.add_modifier.contains(Modifier::BOLD)));
        assert_eq!(glyph_span(text).style.fg, Some(marker_color(state, &theme)));
        let name = text
            .spans
            .iter()
            .find(|span| span.content.contains("Fix"))
            .expect("the name");
        assert_eq!(name.style.fg, Some(colors.list_primary), "{state:?}");
        let detail_text = detail
            .spans
            .iter()
            .find(|span| span.content.contains("FEN6"))
            .expect("the detail");
        assert_eq!(detail_text.style.fg, Some(colors.list_secondary));
    }
    let dropped = item_lines(&todo(TodoState::Cancelled), None, (60, false), &theme);
    let name = dropped[0]
        .spans
        .iter()
        .find(|span| span.content.contains("Fix"))
        .expect("the name");
    assert_eq!(name.style, content_text(&theme));
}

#[test]
fn the_count_is_not_bold_either() {
    let theme = Theme::default();
    let mut app = App::new();
    app.process_command(crate::events::UiCommand::SetTodos(vec![todo(
        TodoState::InProgress,
    )]));
    for (working, frame) in [(false, None), (true, None), (true, Some(3))] {
        let spans = count_spans(&app, &theme, working, frame);
        assert!(
            spans
                .iter()
                .all(|s| !s.style.add_modifier.contains(Modifier::BOLD)),
            "{spans:?}"
        );
    }
}

#[test]
fn a_narrow_drawer_wraps_the_text_under_itself_and_cuts_the_detail() {
    let theme = Theme::default();
    let busy = agent(Some(true), Some(250));
    let current = todo(TodoState::InProgress);
    let lines = item_lines(&current, Some(&busy), (12, false), &theme);
    assert_eq!(texts(&lines)[0], " ◐  Fix the");
    assert!(
        texts(&lines)[1].trim().starts_with("redire"),
        "{:?}",
        texts(&lines)
    );
    assert!(texts(&lines)[2].contains('…'), "{:?}", texts(&lines));
    let name = lines[0]
        .spans
        .iter()
        .find(|span| span.content.contains("Fix"))
        .expect("the name");
    let wrapped = lines[1]
        .spans
        .iter()
        .find(|span| span.content.contains("redire"))
        .expect("the wrap");
    assert_eq!(wrapped.style, name.style, "one tier");
    assert_eq!(Entry::Open(&current).rows(12), lines.len());
    assert_eq!(Entry::Open(&current).rows(60), 2);
}

#[test]
fn a_long_item_stops_wrapping_at_the_most_rows_with_an_ellipsis() {
    let theme = Theme::default();
    let long = TodoView {
        content: "Wire the login handler into the session middleware ".repeat(4),
        ..todo(TodoState::Pending)
    };
    let lines = item_lines(&long, None, (24, false), &theme);
    assert_eq!(lines.len(), MAX_NAME_ROWS + 1, "{:?}", texts(&lines));
    assert!(texts(&lines)[MAX_NAME_ROWS - 1].ends_with('…'));
    assert!(texts(&lines).iter().all(|row| display_width(row) <= 24));
}

#[test]
fn a_closed_item_says_how_it_ended() {
    let theme = Theme::default();
    let by = agent(Some(false), None);
    let done = item_lines(&todo(TodoState::Completed), Some(&by), (60, false), &theme);
    assert_eq!(texts(&done), [" ●  Fix the redirect", "    FEN6 · done"]);
    assert_eq!(glyph_span(&done[0]).style.fg, Some(theme.colors.success));
    let dropped = item_lines(&todo(TodoState::Cancelled), None, (60, false), &theme);
    assert_eq!(texts(&dropped), [" ○  Fix the redirect", "    Cancelled"]);
    let closed = item_lines(&todo(TodoState::Closed), Some(&by), (60, false), &theme);
    assert_eq!(
        texts(&closed),
        [" ○  Fix the redirect", "    FEN6 · closed"]
    );
    assert_eq!(glyph_span(&closed[0]).style.fg, Some(theme.colors.muted));
}

#[test]
fn an_item_marked_completed_without_evidence_is_closed_not_done() {
    let theme = Theme::default();
    let by = agent(Some(false), None);
    let marked = TodoView {
        proof: None,
        ..todo(TodoState::Completed)
    };
    let lines = item_lines(&marked, Some(&by), (60, false), &theme);
    assert_eq!(texts(&lines), [" ○  Fix the redirect", "    FEN6 · closed"]);
    assert_eq!(glyph_span(&lines[0]).style.fg, Some(theme.colors.muted));
    let alone = item_lines(&marked, None, (60, false), &theme);
    assert_eq!(texts(&alone), [" ○  Fix the redirect", "    Closed"]);
    let unread = TodoView {
        proof: Some(crate::events::TodoProof::Reported { pushed: None }),
        ..todo(TodoState::Completed)
    };
    let unread = item_lines(&unread, Some(&by), (60, false), &theme);
    assert_eq!(
        texts(&unread),
        [" ○  Fix the redirect", "    FEN6 · closed"]
    );
    let shipped = TodoView {
        proof: Some(crate::events::TodoProof::Shipped {
            branches: vec!["aura/fix-fen6".into()],
        }),
        ..todo(TodoState::Completed)
    };
    let shipped = item_lines(&shipped, Some(&by), (60, false), &theme);
    assert_eq!(
        texts(&shipped),
        [" ●  Fix the redirect", "    FEN6 · done"],
        "shipped to the queue: done, its merge the queue's"
    );
}

#[test]
fn durations_read_short() {
    assert_eq!(short_duration(Duration::from_secs(12)), "12s");
    assert_eq!(short_duration(Duration::from_secs(250)), "4m");
    assert_eq!(short_duration(Duration::from_secs(3_900)), "1h 5m");
}

#[test]
fn fitting_keeps_the_item_in_progress_and_the_history_row() {
    let pending = todo(TodoState::Pending);
    let current = todo(TodoState::InProgress);
    let mut entries: Vec<Entry<'_>> = vec![Entry::Open(&pending); 6];
    entries[3] = Entry::Open(&current);
    entries.push(Entry::History {
        open: false,
        gap: true,
    });
    // Six items of two rows, and the history row a blank row under them.
    assert_eq!(
        fit(&entries, 14, None, Measure::rows(60)),
        ((0..7).collect(), false)
    );
    assert_eq!(
        fit(&entries, 6, None, Measure::rows(60)),
        (vec![3, 4, 6], true),
        "from the current item, with the history row"
    );
    assert_eq!(
        fit(&entries, 5, None, Measure::rows(60)),
        (vec![3, 6], true),
        "the history row and its blank row take the place of an item"
    );
    assert_eq!(
        fit(&entries, 1, None, Measure::rows(60)),
        (vec![3], true),
        "the current item, cut short"
    );

    let mut late: Vec<Entry<'_>> = vec![Entry::Open(&pending); 6];
    late[5] = Entry::Open(&current);
    late.push(Entry::History {
        open: false,
        gap: true,
    });
    assert_eq!(
        fit(&late, 6, None, Measure::rows(60)),
        (vec![4, 5, 6], true),
        "rows left at the end go to the items before"
    );
}

#[test]
fn an_open_history_fits_from_where_the_wheel_left_it() {
    let open = todo(TodoState::Pending);
    let done = todo(TodoState::Completed);
    // Two open items, the history row at 2, then five closed items.
    let mut entries: Vec<Entry<'_>> = vec![Entry::Open(&open); 2];
    entries.push(Entry::History {
        open: true,
        gap: true,
    });
    entries.extend([Entry::Closed(&done); 5]);
    // Six rows for entries: the header counts what is left out.
    assert_eq!(
        fit(&entries, 6, Some(2), Measure::rows(60)),
        (vec![2, 3, 4], true)
    );
    assert_eq!(
        fit(&entries, 6, Some(4), Measure::rows(60)),
        (vec![4, 5, 6], true)
    );
    assert_eq!(
        fit(&entries, 6, Some(40), Measure::rows(60)),
        (vec![5, 6, 7], true),
        "past the end, the last page"
    );
    assert_eq!(
        fit(&entries, 30, Some(4), Measure::rows(60)),
        ((0..8).collect(), false)
    );
    assert_eq!(
        fit(&entries, 1, Some(3), Measure::rows(60)),
        (vec![3], true),
        "one, cut short"
    );
}

#[test]
fn at_the_desktop_pitch_an_item_line_and_the_history_row_weigh_as_every_lists() {
    use crate::app::ListPitch;
    use crate::renderer::list_drawer::DockPitch;
    let measure = Measure {
        columns: 60,
        pitch: DockPitch::of(ListPitch { cell: 18, gap: 9 }),
    };
    let open = todo(TodoState::Pending);
    assert_eq!(Entry::Open(&open).units(measure), 2 * 23, "two lines");
    let history = |gap| Entry::History { open: false, gap };
    assert_eq!(history(false).units(measure), 27, "a single-line row");
    assert_eq!(history(true).units(measure), 23 + 27, "after a blank line");
    assert_eq!(Entry::Open(&open).units(Measure::rows(60)), 2);
    assert_eq!(history(true).units(Measure::rows(60)), 2);
}
