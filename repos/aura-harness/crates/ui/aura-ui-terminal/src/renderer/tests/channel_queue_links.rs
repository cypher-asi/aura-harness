//! QUEUE's links and times: an entry's branch opens its details in a
//! modal and its PR opens the PR, each underlining under the pointer; its
//! times read relative and redraw the tab only once due.

use super::channel_queue::{queue_app, queue_buffer, row_text, send_queue, zode_queue, TALL};
use super::*;
use crossterm::event::{MouseButton, MouseEventKind};

/// `#zode`'s queue, in a repo on GitHub when `web` says, drawn on a tall
/// screen; returns the row and column the text `text` starts at.
fn linked_queue(app: &mut crate::App, web: Option<&str>, text: &str) -> (u16, u16) {
    send_queue(
        app,
        crate::events::MergeQueueView {
            web: web.map(str::to_string),
            ..zode_queue()
        },
    );
    let rows = render_rows_sized(app, 140, TALL);
    let row = line_with(&rows, text);
    let column = char_column(&rows[row], text);
    (u16::try_from(column).unwrap(), u16::try_from(row).unwrap())
}

#[test]
fn test_a_click_on_a_branch_opens_its_details_and_no_page() {
    let mut app = queue_app();
    let at = linked_queue(&mut app, Some("https://github.com/o/r"), "fix/escapes");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    assert_eq!(app.dialog(), Some(crate::app::Dialog::MergeEntry));
    assert_eq!(app.entry_modal_id(), Some("q2"));
    assert!(app.opened_links().is_empty(), "no page");
}

#[test]
fn test_a_click_on_the_target_row_opens_nothing() {
    let mut app = queue_app();
    let header = linked_queue(&mut app, Some("https://github.com/o/r"), "Merges into");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), header);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), header);
    assert!(app.opened_links().is_empty());
    assert_eq!(app.dialog(), None);
}

#[test]
fn test_a_branch_of_a_repo_off_github_opens_its_details_too() {
    let mut app = queue_app();
    let at = linked_queue(&mut app, None, "fix/escapes");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    assert!(app.opened_links().is_empty());
    assert_eq!(app.entry_modal_id(), Some("q2"));
}

#[test]
fn test_the_pointer_on_a_branch_underlines_it_alone() {
    use ratatui::style::Modifier;
    let mut app = queue_app();
    let at = linked_queue(&mut app, Some("https://github.com/o/r"), "feat/lexer");
    let theme = test_theme();
    let rest = queue_buffer(&mut app, &theme);
    assert!(
        !rest[at].modifier.contains(Modifier::UNDERLINED),
        "plain at rest"
    );
    mouse_at(&mut app, MouseEventKind::Moved, at);
    let lit = queue_buffer(&mut app, &theme);
    assert!(
        lit[at].modifier.contains(Modifier::UNDERLINED),
        "underlined on hover"
    );
    let other = row_of(&lit, "fix/escapes");
    let (x, _) = find_cell(&lit, other, "fix/escapes").unwrap();
    assert!(!lit[(x, other)].modifier.contains(Modifier::UNDERLINED));
}

#[test]
fn test_queue_times_read_relative_and_say_when_they_next_change() {
    let mut app = queue_app();
    let mut queue = zode_queue();
    queue.entries[0].state = crate::events::MergeStateView::Queued;
    queue.entries[0].queued_at =
        (chrono::Local::now() - chrono::Duration::seconds(90)).to_rfc3339();
    send_queue(&mut app, queue);
    let rows = render_rows_sized(&mut app, 140, TALL);
    let top = line_with(&rows, "lexer");
    assert!(
        rows[top + 2].contains("queued 1 minute ago"),
        "{}",
        rows[top + 2]
    );
    let due = app
        .channel_queue_time_due()
        .expect("a time that still changes");
    let due = due
        .saturating_duration_since(std::time::Instant::now())
        .as_secs();
    assert!(
        (28..=31).contains(&due),
        "the next minute, not the next frame: {due}"
    );
    // Every merge of 2024 reads as a date.
    assert!(rows[line_with(&rows, "escapes") + 2].contains("2024"));
}

#[test]
fn test_the_tab_is_drawn_again_only_once_a_time_is_due() {
    use std::time::{Duration, Instant};
    let mut app = queue_app();
    render_rows(&mut app, 140);
    app.set_channel_queue_marks(
        Vec::new(),
        Vec::new(),
        Some(Instant::now() + Duration::from_secs(60)),
    );
    app.take_redraw();
    app.tick();
    assert!(!app.take_redraw(), "not before it is due");
    app.set_channel_queue_marks(
        Vec::new(),
        Vec::new(),
        Some(Instant::now() - Duration::from_secs(1)),
    );
    app.tick();
    assert!(app.take_redraw(), "once it is due");
    app.tick();
    assert!(
        !app.take_redraw(),
        "once only, until the next draw records the next"
    );
}

/// `#zode`'s merged entry with a PR at `pr`, in a repo on GitHub.
fn queue_with_pr(app: &mut crate::App, pr: &str) {
    let mut queue = zode_queue();
    queue.web = Some("https://github.com/o/r".to_string());
    queue.entries[2].pr = Some(pr.to_string());
    send_queue(app, queue);
}

#[test]
fn test_a_click_on_a_pr_opens_it_and_the_branch_opens_the_details() {
    let mut app = queue_app();
    queue_with_pr(&mut app, "https://github.com/o/r/pull/12");
    let rows = render_rows_sized(&mut app, 140, TALL);
    let pr_row = line_with(&rows, "PR #12");
    assert_eq!(pr_row, line_with(&rows, "readme") + 3, "the fourth row");
    assert!(
        !rows.iter().any(|row| row.contains("pull/12")),
        "the number, not the address"
    );
    let pr_x = u16::try_from(char_column(&rows[pr_row], "#12")).unwrap();
    let branch_row = line_with(&rows, "docs/readme");
    let branch_x = u16::try_from(char_column(&rows[branch_row], "docs/readme")).unwrap();
    let click = MouseEventKind::Down(MouseButton::Left);
    mouse_at(&mut app, click, (pr_x, u16::try_from(pr_row).unwrap()));
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (pr_x, u16::try_from(pr_row).unwrap()),
    );
    assert_eq!(app.opened_links(), ["https://github.com/o/r/pull/12"]);
    mouse_at(
        &mut app,
        click,
        (branch_x, u16::try_from(branch_row).unwrap()),
    );
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (branch_x, u16::try_from(branch_row).unwrap()),
    );
    assert_eq!(app.opened_links(), ["https://github.com/o/r/pull/12"]);
    assert_eq!(app.entry_modal_id(), Some("q1"));
}

#[test]
fn test_the_pointer_on_a_pr_underlines_it_and_not_the_branch() {
    use ratatui::style::Modifier;
    let mut app = queue_app();
    queue_with_pr(&mut app, "https://github.com/o/r/pull/12");
    let theme = test_theme();
    let buffer = queue_buffer(&mut app, &theme);
    let pr_row = row_of(&buffer, "PR #12");
    let (pr_x, pr) = find_cell(&buffer, pr_row, "PR #12").unwrap();
    assert!(
        !pr.add_modifier.contains(Modifier::UNDERLINED),
        "plain at rest"
    );
    mouse_at(&mut app, MouseEventKind::Moved, (pr_x + 3, pr_row));
    let buffer = queue_buffer(&mut app, &theme);
    for x in pr_x..pr_x + 6 {
        assert!(
            buffer[(x, pr_row)].modifier.contains(Modifier::UNDERLINED),
            "{x}"
        );
    }
    let branch_row = row_of(&buffer, "docs/readme");
    let (_, branch) = find_cell(&buffer, branch_row, "docs/readme").unwrap();
    assert!(!branch.add_modifier.contains(Modifier::UNDERLINED));
    assert!(row_text(&buffer, pr_row).contains("PR #12"));
}

#[test]
fn test_a_pr_address_without_a_number_fits_its_row_and_still_opens() {
    let mut app = queue_app();
    let url = "https://git.example.com/o/r/merge_requests/new?source=fix-escapes";
    queue_with_pr(&mut app, url);
    let rows = render_rows_sized(&mut app, 140, TALL);
    let pr_row = line_with(&rows, "PR https://git");
    assert!(
        rows[pr_row].contains('…'),
        "cut to its row: {}",
        rows[pr_row]
    );
    let x = u16::try_from(char_column(&rows[pr_row], "https://git")).unwrap();
    let at = (x, u16::try_from(pr_row).unwrap());
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    assert_eq!(app.opened_links(), [url]);
}
