//! The dock under the left panel: a framed box with one cell per app,
//! the app in front in the accent.
//!
//! ```text
//! ┌──────────┬──────────┬──────────┐
//! │  ⌂ HOME  │ PROFILE  │⚙ SETTINGS│
//! └──────────┴──────────┴──────────┘
//! ```
//!
//! The icons are the shared Carbon set's ([`aura_ui::icon::Icon`]). A
//! cell too narrow for its label shows the icon alone. The pointer
//! changes the cell's fill only.

use crate::app::shell::ShellHover;
use crate::renderer::chrome::{body_block, border_color};
use crate::renderer::text::display_width;
use crate::{App, ShellApp, Theme};
use ratatui::{layout::Rect, style::Style, Frame};

/// Rows of the dock: its frame and the row of cells.
pub(in crate::renderer) const DOCK_ROWS: u16 = 3;

/// Shortest left column that keeps the dock: below it the panel keeps
/// every row, so its section headings leave a list room.
const MIN_COLUMN_ROWS: u16 = DOCK_ROWS + 20;

/// Split the left column into the panel and the dock under it, when
/// the column is tall enough for both.
pub(in crate::renderer) fn split(column: Rect) -> (Rect, Option<Rect>) {
    if column.height < MIN_COLUMN_ROWS {
        return (column, None);
    }
    let panel = Rect {
        height: column.height - DOCK_ROWS,
        ..column
    };
    let dock = Rect {
        y: panel.bottom(),
        height: DOCK_ROWS,
        ..column
    };
    (panel, Some(dock))
}

/// The cells of the dock's row inside its frame, one per app, equal
/// widths with a divider column between them; the last takes what the
/// division leaves.
fn cells(inner: Rect) -> [Rect; 3] {
    let count = u16::try_from(ShellApp::ALL.len()).unwrap_or(3);
    let room = inner.width.saturating_sub(count - 1);
    let width = room / count;
    let mut out = [Rect::default(); 3];
    let mut x = inner.x;
    for (k, cell) in out.iter_mut().enumerate() {
        let last = k + 1 == ShellApp::ALL.len();
        let w = if last {
            inner.right().saturating_sub(x)
        } else {
            width
        };
        *cell = Rect::new(x, inner.y, w, inner.height.min(1));
        x = x.saturating_add(w + 1);
    }
    out
}

/// Whether every cell, `width` columns wide, has room for its icon and
/// label: the cells show them all, or the icons alone, so they match.
fn labels_fit(width: u16, hosted: bool) -> bool {
    ShellApp::ALL
        .iter()
        .all(|&app| display_width(&labelled(app, hosted)) <= usize::from(width))
}

/// An app's icon, as the front end draws it: the hosted character when
/// it paints icons itself, else the plain glyph.
fn icon_text(app: ShellApp, hosted: bool) -> Option<&'static str> {
    app.icon().map(|icon| icon.glyph(hosted))
}

/// An app's icon and its label.
fn labelled(app: ShellApp, hosted: bool) -> String {
    match icon_text(app, hosted) {
        Some(icon) => format!("{icon} {}", app.label()),
        None => app.label().to_string(),
    }
}

/// What a cell shows for `app`: its icon and label, or its icon alone;
/// an app with no icon yet shows its initial.
fn cell_text(app: ShellApp, labels: bool, hosted: bool) -> String {
    if labels {
        return labelled(app, hosted);
    }
    icon_text(app, hosted).map_or_else(|| app.label()[..1].to_string(), str::to_string)
}

/// Draw the dock in `area` and record its cells for the pointer.
pub(in crate::renderer) fn render(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let colors = &theme.colors;
    // The panels' frame, blank while the theme has their borders off.
    let block = body_block(false, theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 3 || inner.height == 0 {
        return;
    }
    let cells = cells(inner);
    let buffer = frame.buffer_mut();
    let divider = Style::default().fg(border_color(theme));
    let hosted = app.host_icons();
    let labels = labels_fit(cells[0].width, hosted);
    for (k, (&target, cell)) in ShellApp::ALL.iter().zip(cells).enumerate() {
        let front = app.shell_app() == target;
        let hovered = app.shell_hover() == Some(ShellHover::Dock(target));
        let mut style = Style::default().fg(if front { colors.success } else { colors.muted });
        if hovered {
            style = style.bg(colors.surface_hover);
        }
        buffer.set_style(cell, style);
        let text = cell_text(target, labels, hosted);
        let used = u16::try_from(display_width(&text)).unwrap_or(cell.width);
        let pad = cell.width.saturating_sub(used) / 2;
        buffer.set_stringn(cell.x + pad, cell.y, &text, usize::from(cell.width), style);
        if theme.panel_borders && k + 1 < cells.len() && cell.right() < inner.right() {
            buffer.set_string(cell.right(), cell.y, "│", divider);
        }
    }
    app.set_dock_areas(cells.map(Some));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_share_the_row_with_dividers_between_them() {
        let got = cells(Rect::new(1, 5, 30, 1));
        assert_eq!(got[0], Rect::new(1, 5, 9, 1));
        assert_eq!(got[1], Rect::new(11, 5, 9, 1));
        assert_eq!(got[2], Rect::new(21, 5, 10, 1));
    }

    #[test]
    fn narrow_cells_all_show_their_icons_alone() {
        assert!(!labels_fit(7, false));
        assert!(labels_fit(11, false));
        assert_eq!(cell_text(ShellApp::Settings, false, false), "⚙");
        assert_eq!(cell_text(ShellApp::Home, true, false), "⌂ HOME");
        // No user icon in the set yet: the label, or its initial.
        assert_eq!(cell_text(ShellApp::Profile, true, false), "PROFILE");
        assert_eq!(cell_text(ShellApp::Profile, false, false), "P");
    }

    #[test]
    fn a_front_end_that_paints_icons_gets_their_characters() {
        let home = aura_ui::icon::Icon::Home.hosted();
        assert_eq!(cell_text(ShellApp::Home, false, true), home);
    }

    #[test]
    fn a_short_column_keeps_every_row_for_the_panel() {
        let short = Rect::new(0, 0, 20, MIN_COLUMN_ROWS - 1);
        assert_eq!(split(short), (short, None));
        let tall = Rect::new(0, 2, 20, 30);
        let (panel, dock) = split(tall);
        assert_eq!(panel.bottom(), 29);
        assert_eq!(dock, Some(Rect::new(0, 29, 20, DOCK_ROWS)));
    }
}
