//! The info and side panel keep the design system's rules
//! (`docs/design-system.md`): a heading's label starts in the column the
//! item names under it start in, its chevron in their icon column; a
//! heading reads in capitals in the secondary gray and a chevron in the
//! icon gray; and no blank row follows a heading or a section's content.
//! HISTORY, MEMBERS and TASKS are checked through the lists they hand a
//! front end; QUEUE, whose entries come laid out, on the screen.

use super::channel_history::{history_app, three_posts};
use super::channel_member_folds::folded_app;
use super::channel_queue::{entry, queue_app, queue_buffer, send_queue, zode_queue};
use super::channel_tasks::channel_tasks_app;
use super::*;
use crate::app::{PaneTab, SidePanelTab};
use crate::components::ListHeading;
use crate::design::{self, NAME_COLUMN};
use crate::events::{MergeEntryView, MergeStateView};
use crate::view::{ListItem, ListRow, ListView};
use crate::Icon;
use ratatui::text::Line;

/// Columns the lists are laid out in.
const WIDTH: usize = 44;

/// The list the side panel drew for `tab`, `app` drawn with its panels
/// handed to a front end.
fn side_list(app: &mut crate::App, tab: SidePanelTab) -> ListView {
    app.set_host_panels(true);
    app.select_pane_tab(PaneTab::Side(tab));
    render_rows_sized(app, 160, 50);
    app.pane_views()
        .iter()
        .rev()
        .filter(|view| view.tab == PaneTab::Side(tab))
        .find_map(|view| view.list().cloned())
        .unwrap_or_else(|| panic!("{tab:?} drew no list"))
}

fn text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

/// `line` from column `at` on.
fn from_column(line: &Line<'_>, at: usize) -> String {
    text(line).chars().skip(at).collect()
}

/// Whether `glyph` is a fold chevron, drawn or hosted.
fn is_chevron(glyph: &str) -> bool {
    [Icon::FoldOpen, Icon::FoldClosed]
        .iter()
        .any(|icon| glyph == icon.fallback() || glyph == icon.hosted())
}

/// Check `list` keeps the rules, and return how many headings it has.
fn assert_follows_the_design(list: &ListView, theme: &crate::Theme) -> usize {
    let mut lines: Vec<(bool, Line<'static>)> = Vec::new();
    for row in &list.rows {
        let drawn = row.lines(WIDTH, theme);
        match row {
            ListRow::Heading(heading) => assert_heading(heading, &drawn, theme),
            ListRow::Item(item) => assert_item(item, &drawn[0], theme),
            _ => {}
        }
        let heading = matches!(row, ListRow::Heading(_));
        lines.extend(drawn.into_iter().map(|line| (heading, line)));
    }
    for (at, (_, line)) in lines.iter().enumerate() {
        assert!(
            !text(line).trim().is_empty(),
            "row {at} is blank: {:#?}",
            lines.iter().map(|(_, line)| text(line)).collect::<Vec<_>>()
        );
    }
    lines.iter().filter(|(heading, _)| *heading).count()
}

/// A heading is one row, its label in capitals from the names' column in
/// the heading gray, its chevron in the icon column.
fn assert_heading(heading: &ListHeading, drawn: &[Line<'static>], theme: &crate::Theme) {
    assert_eq!(drawn.len(), 1, "{:?} is one row", heading.label);
    let line = &drawn[0];
    let label = heading.label.to_uppercase();
    assert!(
        from_column(line, NAME_COLUMN).starts_with(&label),
        "{label} from the names' column: {:?}",
        text(line)
    );
    let span = line
        .spans
        .iter()
        .find(|span| span.content == label.as_str());
    let fg = span.and_then(|span| span.style.fg);
    assert_eq!(fg, Some(theme.colors.list_secondary), "{label}'s gray");
    if heading.fold.is_some() {
        assert_chevron(line, theme);
    }
}

/// A top-level item's name starts in the names' column; a chevron in its
/// icon column is the shared one.
fn assert_item(item: &ListItem, first: &Line<'static>, theme: &crate::Theme) {
    let top_level = item.depth == 0 && item.guides.as_deref().is_none_or(str::is_empty);
    if top_level {
        let start: String = item.name.chars().take(4).collect();
        assert!(
            from_column(first, NAME_COLUMN).starts_with(&start),
            "{:?} from the names' column: {:?}",
            item.name,
            text(first)
        );
    }
    if first
        .spans
        .get(1)
        .is_some_and(|span| is_chevron(&span.content))
    {
        assert_chevron(first, theme);
    }
}

/// `line`'s chevron is in the icon column, after the row's inset, in the
/// icon gray.
fn assert_chevron(line: &Line<'_>, theme: &crate::Theme) {
    let chevron = &line.spans[1];
    assert!(is_chevron(&chevron.content), "{:?}", text(line));
    assert_eq!(text(line).chars().position(|c| c != ' '), Some(1));
    assert_eq!(chevron.style.fg, Some(design::icon_color(theme)));
}

#[test]
fn history_heads_each_day_in_one_row_over_its_messages() {
    let theme = test_theme();
    let mut app = history_app(three_posts());
    let list = side_list(&mut app, SidePanelTab::ChannelHistory);
    assert_eq!(assert_follows_the_design(&list, &theme), 1);
    let rows: Vec<String> = list.lines(44, &theme).iter().map(text).collect();
    assert!(rows[0].contains("TUESDAY, JANUARY 2 2024"), "{rows:#?}");
    assert!(rows[1].contains('●'), "the newest message right under it");
}

#[test]
fn members_head_active_and_fold_a_member_with_the_shared_chevron() {
    let theme = test_theme();
    for hosted in [false, true] {
        let mut app = folded_app(false);
        app.set_host_icons(hosted);
        let list = side_list(&mut app, SidePanelTab::ChannelMembers);
        assert_eq!(assert_follows_the_design(&list, &theme), 1, "ACTIVE");
        let reviewer = list
            .rows
            .iter()
            .filter_map(ListRow::item)
            .find(|item| item.name == "reviewer")
            .expect("the folding member");
        let line = reviewer.line(WIDTH, &theme);
        assert_eq!(line.spans[1].content, Icon::FoldClosed.glyph(hosted));
    }
}

#[test]
fn tasks_head_each_day_and_fold_each_plan_with_the_shared_chevron() {
    let theme = test_theme();
    let mut app = channel_tasks_app();
    let list = side_list(&mut app, SidePanelTab::Tasks);
    assert!(assert_follows_the_design(&list, &theme) >= 1, "a day");
    let plan = list
        .rows
        .iter()
        .filter_map(ListRow::item)
        .find(|item| item.name == "Auth rework")
        .expect("the plan");
    assert!(is_chevron(&plan.line(WIDTH, &theme).spans[1].content));
}

/// `#zode`'s queue with its oldest merge queued the day before the rest.
fn two_day_queue() -> crate::events::MergeQueueView {
    let mut queue = zode_queue();
    queue.entries[2] = MergeEntryView {
        queued_at: "2024-11-26T12:00:00Z".to_string(),
        ..entry("q1", "docs/readme", MergeStateView::Merged)
    };
    for newer in &mut queue.entries[..2] {
        newer.queued_at = "2024-11-27T12:00:00Z".to_string();
    }
    queue
}

#[test]
fn queue_heads_each_day_in_the_names_column_with_no_blank_row() {
    let theme = test_theme();
    let mut app = queue_app();
    send_queue(&mut app, two_day_queue());
    let buffer = queue_buffer(&mut app, &theme);
    let newer = row_of(&buffer, "WEDNESDAY, NOVEMBER 27 2024");
    let older = row_of(&buffer, "TUESDAY, NOVEMBER 26 2024");
    let (label_x, _) = find_cell(&buffer, newer, "WEDNESDAY").unwrap();
    let lexer = row_of(&buffer, "lexer");
    let (title_x, _) = find_cell(&buffer, lexer, "lexer").unwrap();
    assert_eq!(label_x, title_x, "the day's label over the merges' titles");
    assert_eq!(lexer, newer + 1, "no blank row under a heading");
    assert_eq!(buffer[(label_x, newer)].fg, theme.colors.list_secondary);
    let chevron = &buffer[(label_x - 3, newer)];
    assert_eq!(chevron.symbol(), Icon::FoldOpen.fallback());
    assert_eq!(chevron.fg, design::icon_color(&theme));
    // The panel's own columns, from the icon column on.
    let row = |y: u16| -> String {
        (label_x - 3..label_x + 20)
            .map(|x| buffer[(x, y)].symbol())
            .collect()
    };
    let above = row(older - 1);
    assert!(
        !above.trim().is_empty(),
        "a day's last merge, then the next day"
    );
    let hold = row_of(&buffer, "Hold the queue");
    let repo = row_of(&buffer, "/src/zode");
    let (hold_x, _) = find_cell(&buffer, hold, "Hold the queue").unwrap();
    let (repo_x, _) = find_cell(&buffer, repo, "/src/zode").unwrap();
    assert_eq!(hold_x, repo_x, "a button's label in the items' column");
    let clear = row_of(&buffer, "Clear the history");
    assert_eq!(
        (clear, newer),
        (hold + 1, clear + 1),
        "no blank row above the first day"
    );
}
