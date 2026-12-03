//! The dock: one icon per app in the footer lane under the left panel,
//! on the row the model selector takes under the Chat column. No frame
//! and no labels; the app in front is in the accent.
//!
//! ```text
//! └──────────────┘ └──────────────────────────────────────┘
//!  ▓⌂▓  ☺   ⚙  HOME qwen3:4b · auto thinking        ● Ready
//! ```
//!
//! The icons are the shared Carbon set's ([`aura_ui::icon::Icon`]). Each
//! cell is a blank column, the icon's two columns and a blank column, so
//! a front end that paints icons itself has the icon's second cell
//! blank and the pointer's fill shows around it. The cells start one
//! column in from the lane, as the footer under the Chat column does.
//! The pointer fills the cell under it and writes the app's name in
//! `muted` after the icons, in place of a tooltip.

use crate::app::shell::ShellHover;
use crate::renderer::EDGE_INSET;
use crate::{App, ShellApp, Theme};
use ratatui::{layout::Rect, style::Style, Frame};

/// Columns of a dock cell: a blank column, the icon's two, a blank one.
const CELL_WIDTH: u16 = 4;

/// Blank columns between two cells, and between the last and the name
/// the pointer shows.
const CELL_GAP: u16 = 1;

/// Split the left `column` into the panel, which runs down to the
/// footer lane, and the lane's `lane_rows` under it, which hold the
/// dock. The panel ends where the Chat column's input box ends.
pub(in crate::renderer) fn split(column: Rect, lane_rows: u16) -> (Rect, Option<Rect>) {
    let lane_rows = lane_rows.min(column.height);
    let panel = Rect {
        height: column.height - lane_rows,
        ..column
    };
    if lane_rows == 0 {
        return (panel, None);
    }
    let lane = Rect {
        y: panel.bottom(),
        height: lane_rows,
        ..column
    };
    (panel, Some(lane))
}

/// The cells on the lane's first row, one per app, left-aligned one
/// column in from each edge; a cell that doesn't fit is left out.
fn cells(lane: Rect) -> [Option<Rect>; 3] {
    let mut out = [None; 3];
    if lane.height == 0 {
        return out;
    }
    let end = lane.right().saturating_sub(EDGE_INSET);
    let mut x = lane.x.saturating_add(EDGE_INSET);
    for cell in &mut out {
        let right = x.saturating_add(CELL_WIDTH);
        if right > end {
            break;
        }
        *cell = Some(Rect::new(x, lane.y, CELL_WIDTH, 1));
        x = right.saturating_add(CELL_GAP);
    }
    out
}

/// Where the name of the app under the pointer goes: after the last
/// cell drawn and a gap, to a column short of the lane's right edge.
fn caption(lane: Rect, cells: &[Option<Rect>; 3]) -> Option<Rect> {
    let last = cells.iter().flatten().last()?;
    let x = last.right().saturating_add(CELL_GAP);
    let end = lane.right().saturating_sub(EDGE_INSET);
    (x < end).then(|| Rect::new(x, last.y, end - x, 1))
}

/// What a cell shows for `app`: its icon alone, the hosted character
/// when the front end paints icons itself, else the plain glyph; an app
/// with no icon shows its initial.
fn cell_text(app: ShellApp, hosted: bool) -> String {
    app.icon().map_or_else(
        || app.label().chars().take(1).collect(),
        |icon| icon.glyph(hosted).to_string(),
    )
}

/// The app whose cell the pointer is over.
fn hovered(app: &App) -> Option<ShellApp> {
    match app.shell_hover() {
        Some(ShellHover::Dock(target)) => Some(target),
        _ => None,
    }
}

/// Draw the dock in `lane` and record its cells for the pointer.
pub(in crate::renderer) fn render(frame: &mut Frame, lane: Rect, app: &mut App, theme: &Theme) {
    let colors = &theme.colors;
    let cells = cells(lane);
    let hosted = app.host_icons();
    let front = app.shell_app();
    let hovered = hovered(app);
    let buffer = frame.buffer_mut();
    for (&target, cell) in ShellApp::ALL.iter().zip(cells) {
        let Some(cell) = cell else { continue };
        let fg = if target == front {
            colors.success
        } else {
            colors.muted
        };
        let mut style = Style::default().fg(fg);
        if hovered == Some(target) {
            style = style.bg(colors.surface_hover);
        }
        buffer.set_style(cell, style);
        let room = usize::from(cell.width - 1);
        buffer.set_stringn(cell.x + 1, cell.y, cell_text(target, hosted), room, style);
    }
    if let (Some(target), Some(area)) = (hovered, caption(lane, &cells)) {
        let style = Style::default().fg(colors.muted);
        buffer.set_stringn(
            area.x,
            area.y,
            target.label(),
            usize::from(area.width),
            style,
        );
    }
    app.set_dock_areas(cells);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_runs_down_to_the_lane_which_spans_the_column() {
        let column = Rect::new(1, 0, 20, 30);
        let (panel, lane) = split(column, 1);
        assert_eq!(panel, Rect::new(1, 0, 20, 29));
        assert_eq!(lane, Some(Rect::new(1, 29, 20, 1)));
        assert_eq!(split(column, 0), (column, None));
    }

    #[test]
    fn cells_start_one_column_in_four_wide_and_one_apart() {
        let got = cells(Rect::new(1, 29, 30, 1));
        assert_eq!(got[0], Some(Rect::new(2, 29, 4, 1)));
        assert_eq!(got[1], Some(Rect::new(7, 29, 4, 1)));
        assert_eq!(got[2], Some(Rect::new(12, 29, 4, 1)));
    }

    #[test]
    fn a_narrow_lane_leaves_out_the_cells_that_dont_fit() {
        let got = cells(Rect::new(0, 0, 11, 1));
        assert!(got[0].is_some() && got[1].is_some(), "{got:?}");
        assert_eq!(got[2], None);
        assert_eq!(cells(Rect::new(0, 0, 5, 1)), [None; 3]);
        assert_eq!(cells(Rect::new(0, 0, 30, 0)), [None; 3]);
    }

    #[test]
    fn the_name_goes_after_the_icons_short_of_the_right_edge() {
        let lane = Rect::new(1, 29, 30, 1);
        let at = caption(lane, &cells(lane));
        assert_eq!(at, Some(Rect::new(17, 29, 13, 1)));
        assert_eq!(caption(lane, &[None; 3]), None);
    }

    #[test]
    fn cells_show_the_icon_alone_never_the_label() {
        for app in ShellApp::ALL {
            for hosted in [false, true] {
                let text = cell_text(app, hosted);
                assert!(!text.contains(app.label()), "{app:?}: {text}");
            }
        }
        assert_eq!(cell_text(ShellApp::Home, false), "⌂");
        assert_eq!(cell_text(ShellApp::Profile, false), "☺");
        assert_eq!(cell_text(ShellApp::Settings, false), "⚙");
        let home = aura_ui::icon::Icon::Home.hosted();
        assert_eq!(cell_text(ShellApp::Home, true), home);
    }
}
