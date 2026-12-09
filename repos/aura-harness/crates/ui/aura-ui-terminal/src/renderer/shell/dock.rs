//! The dock: one icon per app in the footer lane under the left panel,
//! on the row the model selector takes under the Chat column. No frame,
//! no labels and no text on hover; the app in front is in the accent.
//!
//! ```text
//! └──────────────┘ └──────────────────────────────────────┘
//!   ⌂▓   ☺    λ    ⚙     qwen3:4b · auto        ● Ready
//! ```
//!
//! Each cell is the design system's square icon-only button
//! ([`Button::square`]): the app's small icon from the shared Carbon set
//! ([`aura_ui::icon::Icon`]) in its own two columns on one row, with no
//! padding. A cell is about twice as tall as it is wide, so two columns
//! by one row is the grid's square, and a front end that paints icons
//! itself draws the icon at the small icon's size
//! (`IconSize::Small.pixels`) in the middle of it, over the second cell
//! left blank. Every cell is the same size. At rest the icon is muted
//! on no fill; under the pointer the cell takes the button's hover fill
//! and nothing is written beside it.

use crate::app::shell::ShellHover;
use crate::components::{Button, ButtonContent};
use crate::design::{ButtonSize, ICON_COLUMNS};
use crate::renderer::EDGE_INSET;
use crate::zui_look::cell_lines;
use crate::{App, ShellApp, Theme};
use ratatui::{layout::Rect, style::Style, Frame};

/// Columns of a dock cell: a square button's, the small icon's two.
#[allow(clippy::cast_possible_truncation)] // ICON_COLUMNS is 2
const CELL_WIDTH: u16 = ICON_COLUMNS as u16;

/// Blank columns between two cells.
const CELL_GAP: u16 = 3;

/// Blank columns between two cells when every cell fits only that close.
const TIGHT_GAP: u16 = 2;

/// Columns from each edge of the lane to the cells: the footer's inset
/// and a blank column, so the first icon lines up with a list row's text.
const LEAD: u16 = EDGE_INSET + 1;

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

/// The cells on the lane's first row, one per app, left-aligned
/// [`LEAD`] columns in from each edge, [`CELL_GAP`] apart, or
/// [`TIGHT_GAP`] when that fits them all and the wider gap doesn't; a
/// cell that doesn't fit is left out.
fn cells(lane: Rect) -> [Option<Rect>; ShellApp::COUNT] {
    let mut out = [None; ShellApp::COUNT];
    if lane.height == 0 {
        return out;
    }
    let end = lane.right().saturating_sub(LEAD);
    let mut x = lane.x.saturating_add(LEAD);
    let room = end.saturating_sub(x);
    #[allow(clippy::cast_possible_truncation)] // a handful of apps
    let count = ShellApp::COUNT as u16;
    let span = |gap: u16| count * CELL_WIDTH + (count - 1) * gap;
    let gap = if span(CELL_GAP) > room && span(TIGHT_GAP) <= room {
        TIGHT_GAP
    } else {
        CELL_GAP
    };
    for cell in &mut out {
        let right = x.saturating_add(CELL_WIDTH);
        if right > end {
            break;
        }
        *cell = Some(Rect::new(x, lane.y, CELL_WIDTH, 1));
        x = right.saturating_add(gap);
    }
    out
}

/// The square button a cell is for `app`: its icon alone; an app with
/// no icon shows its initial in the icon's columns.
fn cell_button(app: ShellApp) -> Button {
    app.icon().map_or_else(
        || {
            let initial = app.label().chars().take(1).collect();
            Button::new(ButtonContent::Label(initial), ButtonSize::Square)
        },
        Button::square,
    )
}

/// The style a cell is drawn in: the button's, at rest or lit, with the
/// app in front in the accent either way.
fn cell_style(button: &Button, front: bool, theme: &Theme) -> Style {
    let style = button.style(theme);
    if front {
        style.fg(theme.colors.success)
    } else {
        style
    }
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
    let cells = cells(lane);
    let hosted = app.host_icons();
    let front = app.shell_app();
    let hovered = hovered(app);
    let buffer = frame.buffer_mut();
    for (&target, cell) in ShellApp::ALL.iter().zip(cells) {
        let Some(cell) = cell else { continue };
        let button = cell_button(target).with_hover(hovered == Some(target));
        let style = cell_style(&button, target == front, theme);
        cell_lines::ground(buffer, cell, style);
        let room = usize::from(cell.width);
        buffer.set_stringn(cell.x, cell.y, button.text(hosted), room, style);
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
    fn cells_start_two_columns_in_two_wide_and_three_apart() {
        let got = cells(Rect::new(1, 29, 30, 1));
        assert_eq!(got[0], Some(Rect::new(3, 29, 2, 1)));
        assert_eq!(got[1], Some(Rect::new(8, 29, 2, 1)));
        assert_eq!(got[2], Some(Rect::new(13, 29, 2, 1)));
        assert_eq!(got[3], Some(Rect::new(18, 29, 2, 1)));
    }

    #[test]
    fn dev_has_the_cell_just_left_of_settings() {
        let got = cells(Rect::new(1, 29, 30, 1));
        let (dev, settings) = (
            got[ShellApp::Dev.index()].expect("dev's cell"),
            got[ShellApp::Settings.index()].expect("settings' cell"),
        );
        assert_eq!(dev.right() + CELL_GAP, settings.x);
        assert_eq!(ShellApp::ALL[ShellApp::Dev.index() + 1], ShellApp::Settings);
    }

    #[test]
    fn every_cell_is_the_grids_square_and_the_same_size() {
        for width in [11, 16, 30, 80] {
            for cell in cells(Rect::new(0, 4, width, 1)).into_iter().flatten() {
                assert_eq!((cell.width, cell.height), (2, 1), "{cell:?}");
            }
        }
    }

    #[test]
    fn a_lane_too_narrow_for_the_wide_gap_packs_every_cell_closer() {
        let got = cells(Rect::new(0, 0, 23, 1));
        assert!(got.iter().all(Option::is_some), "{got:?}");
        assert_eq!(got[1].map(|cell| cell.x), Some(2 + CELL_WIDTH + TIGHT_GAP));
    }

    #[test]
    fn a_narrow_lane_leaves_out_the_cells_that_dont_fit() {
        let got = cells(Rect::new(0, 0, 11, 1));
        assert!(got[0].is_some() && got[1].is_some(), "{got:?}");
        assert_eq!((got[2], got[3]), (None, None));
        assert_eq!(cells(Rect::new(0, 0, 5, 1)), [None; ShellApp::COUNT]);
        assert_eq!(cells(Rect::new(0, 0, 30, 0)), [None; ShellApp::COUNT]);
    }

    #[test]
    fn a_cell_is_exactly_a_square_buttons_width() {
        for app in ShellApp::ALL {
            assert_eq!(cell_button(app).width(), usize::from(CELL_WIDTH), "{app:?}");
            assert_eq!(cell_button(app).size, ButtonSize::Square);
        }
    }

    #[test]
    fn cells_show_the_icon_alone_never_the_label() {
        for app in ShellApp::ALL {
            for hosted in [false, true] {
                let text = cell_button(app).text(hosted);
                assert!(!text.contains(app.label()), "{app:?}: {text}");
            }
        }
        assert_eq!(cell_button(ShellApp::Home).text(false), "⌂ ");
        assert_eq!(cell_button(ShellApp::Profile).text(false), "☺ ");
        assert_eq!(cell_button(ShellApp::Dev).text(false), "λ ");
        assert_eq!(cell_button(ShellApp::Settings).text(false), "⚙ ");
        let home = aura_ui::icon::Icon::Home.hosted();
        assert_eq!(cell_button(ShellApp::Home).text(true), format!("{home} "));
    }

    #[test]
    fn the_app_in_front_stays_in_the_accent_under_the_pointer() {
        let theme = Theme::default();
        let lit = cell_button(ShellApp::Home).with_hover(true);
        let style = cell_style(&lit, true, &theme);
        assert_eq!(style.fg, Some(theme.colors.success));
        assert_eq!(style.bg, Some(theme.colors.surface_hover));
        let rest = cell_style(&cell_button(ShellApp::Profile), false, &theme);
        let plain = crate::design::button_text(&theme);
        assert_eq!((rest.fg, rest.bg), (plain.fg, plain.bg));
    }

    #[test]
    fn every_cell_carries_the_icon_button_mark_of_a_square() {
        let theme = Theme::default();
        for app in ShellApp::ALL {
            let mut cell = ratatui::buffer::Cell::default();
            cell.set_style(cell_style(&cell_button(app), false, &theme));
            let mark = crate::components::icon_button_mark(&cell);
            assert_eq!(mark, Some((CELL_WIDTH, 0)), "{app:?}");
        }
    }
}
