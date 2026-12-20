//! QUEUE's list: each merge is an item of four rows drawn like MEMBERS
//! (a dot, the title and the agent's code; then muted the branch, the
//! state and its timing, and why it stopped or its PR), under the
//! target's row, then BROKEN and the hold on lines of their own.

use super::channels::channels_app;
use super::*;
use crate::events::ChannelCommand;
use crate::events::{MergeEntryView, MergeQueueView, MergeStateView, UiCommand, UiEvent};

/// When a merge of the tests was queued, on the reader's clock.
pub(super) fn queued_at() -> String {
    crate::wall_clock::local_rfc3339(2024, 11, 27, (20, 31, 0))
}

/// When a merge of the tests finished, on the reader's clock.
fn finished_at() -> String {
    crate::wall_clock::local_rfc3339(2024, 11, 27, (20, 44, 0))
}

/// [`channels_app`] with `#zode` open on its QUEUE tab.
pub(super) fn queue_app() -> crate::App {
    use crate::app::{PaneTab, SidePanelTab};
    let mut app = channels_app();
    app.hold_opened_links();
    app.open_channel_by_id("c1");
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelQueue));
    assert_eq!(app.side_tab(), SidePanelTab::ChannelQueue);
    app
}

/// Click the entry titled `title` on its third row, which has no links:
/// its detail opens.
pub(super) fn open_entry(app: &mut crate::App, title: &str) {
    let buffer = queue_buffer(app, &test_theme());
    let y = row_of(&buffer, title);
    let x = dot_x(&buffer, y, title);
    let click = crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left);
    mouse_at(app, click, (x + 3, y + 2));
    let up = crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left);
    mouse_at(app, up, (x + 3, y + 2));
}

/// Press `code` with nothing typed.
pub(super) fn press(app: &mut crate::App, code: crossterm::event::KeyCode) {
    let _ = app.handle_key(crossterm::event::KeyEvent::from(code));
}

/// An entry `id` of branch `branch` in `state`, pushed by `RE36`.
pub(super) fn entry(id: &str, branch: &str, state: MergeStateView) -> MergeEntryView {
    MergeEntryView {
        id: id.to_string(),
        branch: branch.to_string(),
        head: format!("{id}abc1"),
        agent: Some("RE36".to_string()),
        state,
        queued_at: queued_at(),
        ..MergeEntryView::default()
    }
}

/// `#zode`'s queue, newest first: a running merge, a failed one and a
/// merged one.
pub(super) fn zode_queue() -> MergeQueueView {
    MergeQueueView {
        target: "main".to_string(),
        repo: "/src/zode".to_string(),
        entries: vec![
            MergeEntryView {
                // The queue date anchors the day heading; the running duration
                // in the snapshots must not grow with the wall clock.
                started_at: Some((chrono::Utc::now() - chrono::Duration::days(738)).to_rfc3339()),
                ..entry("q3", "feat/lexer", MergeStateView::Running)
            },
            MergeEntryView {
                finished_at: Some(finished_at()),
                attempts: 2,
                detail: Some("cargo test failed".to_string()),
                ..entry("q2", "fix/escapes", MergeStateView::Failed)
            },
            MergeEntryView {
                finished_at: Some(finished_at()),
                merged: Some("9f8e7d6".to_string()),
                ..entry("q1", "docs/readme", MergeStateView::Merged)
            },
        ],
        older: 0,
        broken: None,
        web: None,
        paused: None,
        cleared: None,
        lease_released: None,
        runner: None,
        runner_heard: None,
        live: Vec::new(),
        leaves: 0,
    }
}

/// Send `queue` to `app` as `#zode`'s.
pub(super) fn send_queue(app: &mut crate::App, queue: MergeQueueView) {
    app.process_command(UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".to_string(),
        queue,
    }));
}

/// Rows of a screen tall enough for the whole queue below the channel's
/// TASKS, which shares the column.
pub(super) const TALL: u16 = 70;

/// The screen of `app`, tall enough for the whole queue.
pub(super) fn queue_buffer(app: &mut crate::App, theme: &crate::Theme) -> ratatui::buffer::Buffer {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, TALL)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, theme))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The column of the dot of the entry titled `title`, on its first row
/// `y`: three columns before the title, in the icon column.
pub(super) fn dot_x(buffer: &ratatui::buffer::Buffer, y: u16, title: &str) -> u16 {
    find_cell(buffer, y, title).unwrap().0 - 3
}

/// The events `app` sent, from `rx`.
pub(super) fn sent(rx: &mut tokio::sync::mpsc::Receiver<UiEvent>) -> Vec<UiEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[test]
fn test_an_open_channel_lists_members_queue_tasks_info_history() {
    let mut app = channels_app();
    app.open_channel_by_id("c1");
    let rows = render_rows(&mut app, 140);
    // Five tabs: at this width MEMBERS and HISTORY take their short labels.
    let (bar, widths) = header_bar(&rows, "MBR");
    let row = &rows[bar];
    let columns = ["MBR", "QUEUE", "TASKS", "INFO", "HIS"].map(|tab| char_column(row, tab));
    assert!(columns.windows(2).all(|pair| pair[0] < pair[1]), "{row}");
    // QUEUE is the cell right after MEMBERS': only a divider between them.
    let (members, queue) = (columns[0], columns[1]);
    let between: String = row
        .chars()
        .skip(members + 3)
        .take(queue - members - 3)
        .collect();
    assert_eq!(between.trim(), "│", "{row}");
    assert_eq!(widths.len(), 5, "{widths:?}");
}

#[test]
fn test_queue_lists_every_merge_newest_first_four_rows_each() {
    let mut app = queue_app();
    send_queue(&mut app, zode_queue());
    let rows = render_rows_sized(&mut app, 140, TALL);
    let header = line_with(&rows, "Merges into main");
    let running = line_with(&rows, "lexer");
    let failed = line_with(&rows, "escapes");
    let merged = line_with(&rows, "readme");
    assert!(
        line_with(&rows, "NOVEMBER") < running,
        "the first day on top"
    );
    assert!(merged < header, "the target docked under the list");
    assert_eq!(
        (failed - running, merged - failed),
        (4, 4),
        "four rows an entry"
    );
    for (top, branch, state) in [
        (running, "feat/lexer", "testing"),
        (failed, "fix/escapes", "failed Nov 27 2024"),
        (merged, "docs/readme", "landed Nov 27 2024"),
    ] {
        assert!(
            rows[top].contains("RE36"),
            "the code on the title row: {}",
            rows[top]
        );
        assert!(!rows[top].contains(branch), "{}", rows[top]);
        assert!(rows[top + 1].contains(branch), "{}", rows[top + 1]);
        assert!(rows[top + 2].contains(state), "{}", rows[top + 2]);
    }
    assert!(
        rows[failed + 3].contains("cargo test failed"),
        "why it failed"
    );
    assert!(
        rows[merged + 3].contains("landed as 9f8e7d6"),
        "the commit it landed as: {}",
        rows[merged + 3]
    );
    for (top, id) in [(running, "q3 · "), (failed, "q2 · "), (merged, "q1 · ")] {
        assert!(rows[top + 2].contains(id), "its id: {}", rows[top + 2]);
    }
    // A merge that ran once does not count its attempts; one that ran
    // twice does, on the third row, which a narrow panel cuts.
    let failed_state = app.open_channel_queue().unwrap().entries[1].clone();
    assert_eq!(failed_state.attempts, 2);
    assert!(
        !rows[merged + 2].contains("attempt"),
        "{}",
        rows[merged + 2]
    );
}

/// `#zode`'s queue with one entry in each state, by title.
fn every_state() -> MergeQueueView {
    let done = |entry: MergeEntryView| MergeEntryView {
        finished_at: Some(finished_at()),
        ..entry
    };
    MergeQueueView {
        entries: vec![
            entry("q6", "aura/queued-one", MergeStateView::Queued),
            entry("q5", "aura/testing-one", MergeStateView::Running),
            done(entry("q4", "aura/landed-one", MergeStateView::Merged)),
            done(entry("q3", "aura/failed-one", MergeStateView::Failed)),
            MergeEntryView {
                parked: true,
                ..entry("q2", "aura/parked-one", MergeStateView::Queued)
            },
            done(entry(
                "q1",
                "aura/superseded-one",
                MergeStateView::Superseded,
            )),
        ],
        ..zode_queue()
    }
}

#[test]
fn test_each_state_has_its_dot_its_title_in_list_primary_and_muted_rows() {
    let mut app = queue_app();
    send_queue(&mut app, every_state());
    let theme = test_theme();
    let buffer = queue_buffer(&mut app, &theme);
    let c = &theme.colors;
    // A merge under test spins, as a working member does.
    let spinner = app.spinner_char();
    for (title, glyph, color, said) in [
        ("queued-one", "●", c.muted, "queued Nov 27 2024"),
        ("testing-one", spinner, c.muted, "testing · "),
        ("landed-one", "●", c.success, "landed Nov 27 2024"),
        ("failed-one", "●", c.error, "failed Nov 27 2024"),
        ("parked-one", "○", c.muted, "parked · queued"),
        ("superseded-one", "○", c.muted, "superseded Nov 27"),
    ] {
        let y = row_of(&buffer, title);
        let x = dot_x(&buffer, y, title);
        assert_eq!(buffer[(x, y)].symbol(), glyph, "{title}");
        assert_eq!(buffer[(x, y)].fg, color, "{title}'s dot");
        let (_, cell) = find_cell(&buffer, y, title).unwrap();
        assert_eq!(cell.fg, Some(c.list_primary), "{title} in list_primary");
        let state = row_text(&buffer, y + 2);
        assert!(state.contains(said), "{title}: {state}");
        for below in 1..4 {
            let text = buffer[(x + 3, y + below)].clone();
            if !text.symbol().trim().is_empty() {
                assert_eq!(text.fg, c.list_secondary, "{title} row {below}");
            }
        }
    }
    let parked = row_of(&buffer, "parked-one");
    assert!(row_text(&buffer, parked + 3).contains("waits for main to be fixed"));
}

#[test]
fn test_entries_running_together_say_they_run_as_a_batch() {
    let mut app = queue_app();
    let mut queue = every_state();
    for at in [0, 2, 3] {
        queue.entries[at].state = MergeStateView::Running;
    }
    queue.entries[1].started_at =
        Some((chrono::Local::now() - chrono::Duration::minutes(2)).to_rfc3339());
    send_queue(&mut app, queue);
    let rows = render_rows_sized(&mut app, 140, TALL);
    let testing = line_with(&rows, "testing-one");
    // Four run: each says so, and how long it has run.
    let said = &rows[testing + 2];
    assert!(said.contains("in batch of 4 · 2"), "{said}");
    let batches = rows.iter().filter(|row| row.contains("in batch of 4"));
    assert_eq!(batches.count(), 4);
}

#[test]
fn test_a_running_entry_counts_from_when_it_started() {
    let mut app = queue_app();
    let mut queue = zode_queue();
    let started = chrono::Local::now() - chrono::Duration::seconds(150);
    queue.entries[0].started_at = Some(started.to_rfc3339());
    send_queue(&mut app, queue);
    let rows = render_rows_sized(&mut app, 140, TALL);
    let top = line_with(&rows, "lexer");
    assert!(
        rows[top + 2].contains("testing · 2 min"),
        "{}",
        rows[top + 2]
    );
}

#[test]
fn test_long_titles_and_reasons_end_in_an_ellipsis() {
    let mut app = queue_app();
    let mut queue = zode_queue();
    queue.entries[1].branch = "aura/a-very-long-branch-name-that-cannot-fit-rus206".to_string();
    queue.entries[1].failing_tests =
        vec!["parser::escapes::a_really_long_test_name_that_overflows".to_string()];
    send_queue(&mut app, queue);
    let rows = render_rows_sized(&mut app, 140, TALL);
    let top = line_with(&rows, "a-very-long");
    assert!(
        rows[top].contains('…') && rows[top].contains("RE36"),
        "{}",
        rows[top]
    );
    assert!(
        rows[top + 3].contains("parser::escapes"),
        "{}",
        rows[top + 3]
    );
    assert!(rows[top + 3].contains('…'), "{}", rows[top + 3]);
}

#[test]
fn test_queue_tab_has_no_bold_and_only_its_dots_colored() {
    use ratatui::style::Modifier;
    let mut app = queue_app();
    send_queue(&mut app, every_state());
    let theme = test_theme();
    let buffer = queue_buffer(&mut app, &theme);
    let top = row_of(&buffer, "Merges into");
    let x0 = find_cell(&buffer, top, "Merges into").unwrap().0 - 1;
    let plain = [
        theme.colors.foreground,
        theme.colors.list_primary,
        theme.colors.muted,
        theme.colors.secondary,
        ratatui::style::Color::Reset,
    ];
    for y in top..row_of(&buffer, "superseded-one") + 4 {
        for x in x0..buffer.area.width {
            let cell = &buffer[(x, y)];
            if cell.symbol() == "│" {
                break;
            }
            assert!(!cell.modifier.contains(Modifier::BOLD), "bold at {x},{y}");
            if cell.symbol().trim().is_empty() || ["●", "◐", "○"].contains(&cell.symbol()) {
                continue;
            }
            assert!(
                plain.contains(&cell.fg),
                "{:?} colored at {x},{y}",
                cell.symbol()
            );
        }
    }
}

#[test]
fn test_queue_tab_without_merges_says_where_they_come_from() {
    let mut app = queue_app();
    let screen = render_rows(&mut app, 140).join("\n");
    assert!(screen.contains("No merges yet."), "{screen}");
    assert!(!screen.contains("Merges into"), "{screen}");

    send_queue(
        &mut app,
        MergeQueueView {
            target: "main".to_string(),
            repo: "/src/zode".to_string(),
            ..MergeQueueView::default()
        },
    );
    let rows = render_rows(&mut app, 140);
    let header = line_with(&rows, "Merges into main");
    assert!(
        line_with(&rows, "No merges yet.") < header,
        "the note on top, the target docked under it"
    );
    assert!(rows[header - 1].contains("────"), "{}", rows[header - 1]);
}

#[test]
fn test_an_empty_queue_names_its_own_target() {
    let mut app = queue_app();
    send_queue(
        &mut app,
        MergeQueueView {
            target: "trunk".to_string(),
            repo: "/src/zode".to_string(),
            ..MergeQueueView::default()
        },
    );
    let screen = render_rows(&mut app, 200).join("\n");
    assert!(screen.contains("Merges into trunk"), "{screen}");
    let queue = app.open_channel_queue().cloned();
    let lines = super::super::channel_queue::queue_lines(queue.as_ref(), 400, &test_theme());
    let text: String = lines.iter().map(ToString::to_string).collect();
    assert!(text.contains("merges into `trunk` one at a time"), "{text}");
    assert!(!text.contains("main"), "{text}");
}

#[test]
fn test_queue_tab_is_picked_by_click_and_shift_arrows_cycle_the_channel_tabs() {
    use crate::app::SidePanelTab;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
    let mut app = channels_app();
    app.open_channel_by_id("c1");
    assert_eq!(app.side_tab(), SidePanelTab::ChannelMembers);
    let rows = render_rows(&mut app, 140);
    let bar = line_with(&rows, "QUEUE");
    let column = char_column(&rows[bar], "QUEUE");
    let at = |n: usize| u16::try_from(n).unwrap();
    let click = MouseEventKind::Down(MouseButton::Left);
    mouse_at(&mut app, click, (at(column + 1), at(bar)));
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (at(column + 1), at(bar)),
    );
    assert_eq!(app.side_tab(), SidePanelTab::ChannelQueue);
    let screen = render_rows(&mut app, 140).join("\n");
    assert!(screen.contains("No merges yet."), "{screen}");

    // Shift+→ with nothing typed moves the chat's tabs, not these.
    let _ = app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
    assert_eq!(app.side_tab(), SidePanelTab::ChannelQueue);
}

/// [`queue_app`] sending its events to the receiver returned.
pub(super) fn queue_app_with_events() -> (crate::App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let mut app = queue_app();
    let (tx, rx) = tokio::sync::mpsc::channel(64);
    app.link.event_tx = Some(tx);
    (app, rx)
}

#[test]
fn test_an_open_entry_says_what_it_waits_for_and_the_detail_where_it_came_from() {
    let mut app = queue_app();
    let mut queue = zode_queue();
    queue.entries[0].found_on_github = true;
    queue.entries[0].waiting = Some("being built and tested on the cloud runner".to_string());
    queue.entries[0].pr_node = Some("PR244".into());
    queue.entries[0].pr = Some("https://github.com/o/r/pull/244".to_string());
    queue.entries[0].overlaps = vec![
        "q2 fix/escapes (RE36): src/lexer.rs".to_string(),
        "worktree feat/tokens (RE37): src/lexer.rs".to_string(),
    ];
    send_queue(&mut app, queue);
    let rows = render_rows_sized(&mut app, 140, TALL);
    let top = line_with(&rows, "lexer");
    assert!(
        rows[top + 3].contains("PR #244 · being built and"),
        "{}",
        rows[top + 3]
    );
    assert!(!rows
        .iter()
        .any(|r| r.contains("on GitHub") || r.contains("overlaps 2")));

    open_entry(&mut app, "lexer");
    let rows = render_rows_sized(&mut app, 140, TALL);
    assert!(rows[line_with(&rows, "Found")].contains("on GitHub"));
    assert!(rows[line_with(&rows, "Pushed")].contains("q3abc1"));
    assert!(rows[line_with(&rows, "Overlaps")].contains("fix/escapes"));
}

/// The text of row `y` of `buffer`.
pub(super) fn row_text(buffer: &ratatui::buffer::Buffer, y: u16) -> String {
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}
