//! The right-click menu of the projects list, drawn over the panels just
//! below and right of the cell clicked, and moved up or left to stay on
//! screen. Its items are drawn like list rows: the highlighted one, under
//! the pointer or the keyboard cursor, gets the hover background across the
//! whole row.
//!
//! An item with a submenu ends in `›`. Its submenu, the workspaces to move
//! a project to or an integration's settings, is a second box with its
//! first entry on the item's row, right of the menu, or left of it when
//! there is no room on the right, and moved up to stay on screen.

use super::hud::truncate;
use super::text::display_width;
use crate::app::{AppState, MenuTarget, SubmenuEntry, WorkspaceTarget};
use crate::components::{fill_style, popup_block, CellState};
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Paragraph},
    Frame,
};

/// Blank space on each side of a label.
const GUTTER: &str = " ";
/// What ends the row of an item that opens a submenu.
const SUBMENU_MARK: &str = "›";
/// Least space between a label and [`SUBMENU_MARK`].
const MARK_GAP: usize = 2;
/// Widest a workspace's title or a setting's value gets in the submenu,
/// in cells.
const MAX_TITLE: usize = 28;

/// Render the context menu, if one is open, and record where it went.
pub(super) fn render_context_menu(frame: &mut Frame, app: &mut App, theme: &Theme) {
    if !matches!(app.state(), AppState::Idle | AppState::Processing) {
        return;
    }
    let Some(menu) = app.context_menu() else {
        return;
    };
    let rows: Vec<(&str, bool)> = menu
        .items
        .iter()
        .map(|&item| (app.menu_label(menu, item), item.has_submenu()))
        .collect();
    let (anchor, selected) = (menu.anchor, menu.selected);
    // A submenu is only open beside the highlighted item.
    let parent = menu.submenu.is_some().then_some(menu.selected);

    let screen = frame.area();
    let widest = rows
        .iter()
        .map(|&(label, opens)| display_width(label) + if opens { MARK_GAP + 1 } else { 0 })
        .max()
        .unwrap_or(0);
    let inner_width = widest + 2 * GUTTER.len();
    let (width, height) = box_size(screen, inner_width, rows.len());
    let x = anchor.x.min(screen.right().saturating_sub(width));
    let below = anchor.y.saturating_add(1);
    let y = if below.saturating_add(height) <= screen.bottom() {
        below
    } else {
        anchor.y.saturating_sub(height).max(screen.y)
    };
    let area = Rect {
        x,
        y,
        width,
        height,
    };

    let lines = menu_lines(&rows, inner_width, selected, theme);
    draw_box(frame, theme, area, lines);
    app.set_context_menu_area(area);

    if let Some(parent) = parent {
        let row = area
            .y
            .saturating_add(1)
            .saturating_add(u16::try_from(parent).unwrap_or(u16::MAX));
        render_submenu(frame, app, theme, area, row);
    }
}

/// Draw the open submenu beside `menu`, its first entry on `row`, and
/// record where it went.
fn render_submenu(frame: &mut Frame, app: &mut App, theme: &Theme, menu: Rect, row: u16) {
    let Some((target, submenu)) = app
        .context_menu()
        .and_then(|menu| Some((&menu.target, menu.submenu.as_ref()?)))
    else {
        return;
    };
    let entries: Vec<(String, String)> = submenu
        .entries
        .iter()
        .map(|entry| entry_label(app, target, entry))
        .collect();
    let selected = submenu.selected;

    let screen = frame.area();
    let widest = entries
        .iter()
        .map(|(label, value)| display_width(label) + display_width(value))
        .max()
        .unwrap_or(0);
    let inner_width = widest + 2 * GUTTER.len();
    let (width, height) = box_size(screen, inner_width, entries.len());
    let x = if menu.right().saturating_add(width) <= screen.right() {
        menu.right()
    } else if menu.x.saturating_sub(screen.x) >= width {
        menu.x - width
    } else {
        // Room on neither side: as far right as it fits, over the menu.
        screen.right().saturating_sub(width)
    };
    let y = row
        .saturating_sub(1)
        .min(screen.bottom().saturating_sub(height))
        .max(screen.y);
    let area = Rect {
        x,
        y,
        width,
        height,
    };

    let lines = submenu_lines(entries, inner_width, selected, theme);
    draw_box(frame, theme, area, lines);
    app.set_context_submenu_area(area);
}

/// The width and height of a box of `rows` rows `inner_width` wide
/// inside its border, kept within `screen`.
fn box_size(screen: Rect, inner_width: usize, rows: usize) -> (u16, u16) {
    let width = u16::try_from(inner_width + 2)
        .unwrap_or(u16::MAX)
        .min(screen.width);
    let height = u16::try_from(rows + 2)
        .unwrap_or(u16::MAX)
        .min(screen.height);
    (width, height)
}

/// The menu's rows, an item opening a submenu ended by [`SUBMENU_MARK`].
fn menu_lines(
    rows: &[(&str, bool)],
    inner_width: usize,
    selected: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    rows.iter()
        .enumerate()
        .map(|(index, &(label, opens))| {
            let rest = if opens {
                let pad = inner_width.saturating_sub(display_width(label) + 2 * GUTTER.len() + 1);
                format!("{}{SUBMENU_MARK}{GUTTER}", " ".repeat(pad))
            } else {
                let pad = inner_width.saturating_sub(display_width(label) + GUTTER.len());
                " ".repeat(pad)
            };
            row_line(theme, (format!("{GUTTER}{label}"), rest), index == selected)
        })
        .collect()
}

/// The submenu's rows: each entry's label, then what it says beside it.
fn submenu_lines(
    entries: Vec<(String, String)>,
    inner_width: usize,
    selected: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    entries
        .into_iter()
        .enumerate()
        .map(|(index, (label, value))| {
            let used = display_width(&label) + display_width(&value) + GUTTER.len();
            let rest = format!("{value}{}", " ".repeat(inner_width.saturating_sub(used)));
            row_line(theme, (format!("{GUTTER}{label}"), rest), index == selected)
        })
        .collect()
}

/// What a submenu entry of the menu opened on `target` reads: its label,
/// and what it says beside it after a gap, or nothing.
fn entry_label(app: &App, target: &MenuTarget, entry: &SubmenuEntry) -> (String, String) {
    match entry {
        SubmenuEntry::Workspace(to) => workspace_label(app.workspace_labels(), *to),
        SubmenuEntry::Setting(key) => setting_label(app, target, key),
    }
}

/// `Workspace 2` and its title, `  NOTES / CC`, or `New workspace`.
/// Workspaces are numbered from 1, as the tab bar shows them.
fn workspace_label(titles: &[String], target: WorkspaceTarget) -> (String, String) {
    match target {
        WorkspaceTarget::New => ("New workspace".to_string(), String::new()),
        WorkspaceTarget::Existing(index) => {
            let title = titles
                .get(index)
                .map(|title| title.trim())
                .filter(|title| !title.is_empty())
                .map(|title| format!("  {}", truncate(title, MAX_TITLE)));
            (
                format!("Workspace {}", index + 1),
                title.unwrap_or_default(),
            )
        }
    }
}

/// What setting `key` of the integration the menu is on reads: its
/// label, then its value when it has one (`Console URL`,
/// `  https://app.boxd.sh`).
fn setting_label(app: &App, target: &MenuTarget, key: &str) -> (String, String) {
    let MenuTarget::Integration(id) = target else {
        return (key.to_string(), String::new());
    };
    let Some(field) = app.integration_settings(id).iter().find(|f| f.key == key) else {
        return (key.to_string(), String::new());
    };
    let value = field
        .value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|value| format!("  {}", truncate(value, MAX_TITLE)));
    (field.label.clone(), value.unwrap_or_default())
}

/// A row of a menu, lit across when it is the highlighted one: its label
/// in the list's first tier, then `rest`, what it says beside it, in the
/// second.
fn row_line(theme: &Theme, (label, rest): (String, String), selected: bool) -> Line<'static> {
    let state = CellState::of(false, selected);
    let style = |fg| {
        let cell = fill_style(theme, state, Style::default().fg(fg));
        cell.bg.map_or(cell.text, |bg| cell.text.bg(bg))
    };
    Line::from(vec![
        Span::styled(label, style(theme.colors.list_primary)),
        Span::styled(rest, style(theme.colors.list_secondary)),
    ])
}

fn draw_box(frame: &mut Frame, theme: &Theme, area: Rect, lines: Vec<Line<'_>>) {
    let block = popup_block(None, None, theme);
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_submenu_entry_reads_its_label_then_its_value_in_two_tiers() {
        let theme = Theme::cyber();
        let colors = &theme.colors;
        let titles = ["notes / cc".to_string()];
        let entries = vec![
            workspace_label(&titles, WorkspaceTarget::Existing(0)),
            workspace_label(&titles, WorkspaceTarget::New),
        ];
        let lines = submenu_lines(entries, 30, 1, &theme);
        let spans = |row: usize| -> Vec<(String, Option<ratatui::style::Color>)> {
            lines[row]
                .spans
                .iter()
                .map(|span| (span.content.to_string(), span.style.fg))
                .collect()
        };
        assert_eq!(
            spans(0),
            [
                (" Workspace 1".to_string(), Some(colors.list_primary)),
                (
                    format!("  notes / cc{}", " ".repeat(6)),
                    Some(colors.list_secondary)
                ),
            ]
        );
        assert_eq!(spans(1)[0].1, Some(colors.list_primary));
        assert!(
            lines[1]
                .spans
                .iter()
                .all(|span| span.style.bg == Some(colors.surface_hover)),
            "the highlighted entry is lit across: {:?}",
            lines[1]
        );
    }
}
