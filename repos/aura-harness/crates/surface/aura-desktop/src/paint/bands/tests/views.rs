//! A list the desktop draws from its view paints the pixels its cells
//! would, whatever the grid holds under it, and what is drawn over it
//! still comes from the grid.

use super::*;
use aura_ui_terminal::components::{CellState, StatusIcon};
use aura_ui_terminal::view::{BodyView, ListItem, ListRow, ListView, PaneView, RowEnd};
use aura_ui_terminal::{PaneTab, SidePanelTab, Theme};

/// Two steps of TRACE in a panel over the whole grid, the second
/// highlighted, drawn in the band's two tall rows.
fn steps(theme: &Theme) -> PaneView {
    let step = |name: &str, state| {
        ListRow::Item(ListItem {
            detail: Some("ran".into()),
            end: Some(RowEnd::Text("#3".into())),
            ..ListItem::new(state, StatusIcon::new("✓", theme.colors.success), name)
        })
    };
    PaneView {
        tab: PaneTab::Side(SidePanelTab::Trace),
        panel: Rect::new(0, 0, COLS, ROWS),
        rows: Rect::new(1, 0, COLS - 2, 2),
        pinned: None,
        body: BodyView::List(Box::new(ListView {
            rows: vec![
                step("Read", CellState::Normal),
                step("Edit", CellState::Selected),
            ],
            total: 2,
            ..ListView::default()
        })),
    }
}

/// [`band`] over what `buffer` holds when the panels are drawn, and
/// what `then` draws over it.
fn band_of(buffer: &mut Buffer, then: impl FnOnce(&mut Buffer)) -> ListBand {
    let mut band = band();
    band.capture(buffer);
    then(buffer);
    band.cover(buffer);
    band
}

/// The grid as the terminal draws `view` in it, and its content runs.
fn grid_of(view: &PaneView, theme: &Theme) -> (Buffer, Vec<ContentRun>) {
    let (rows, runs) = view.draw(COLS, theme);
    let mut grid = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    grid.content[..rows.content.len()].clone_from_slice(&rows.content);
    (grid, runs)
}

#[test]
fn a_list_from_its_view_paints_what_its_cells_would() {
    let theme = Theme::by_name("cyber");
    let view = steps(&theme);
    let panes = [view.panel];
    let (mut grid, runs) = grid_of(&view, &theme);
    let band = band_of(&mut grid, |_| {});
    let (from_cells, _) = paint_view(&grid, &[band], &[], (&runs, &panes, &[]));

    let mut stale = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    stale.set_string(1, 0, "stale rows", Style::default().bg(RED));
    let band = band_of(&mut stale, |_| {});
    let lists = [PanelList::new(&view, COLS, &theme)];
    let (from_view, _) = paint_view(&stale, &[band], &[], (&[], &panes, &lists));
    assert!(
        fills(&from_view, (200, 0, 0)).is_empty(),
        "none of the grid's rows"
    );
    assert!(from_view == from_cells, "the same quads as from the cells");
}

#[test]
fn a_menu_over_a_list_from_its_view_comes_from_the_grid() {
    let theme = Theme::by_name("cyber");
    let view = steps(&theme);
    let panes = [view.panel];
    let lists = [PanelList::new(&view, COLS, &theme)];
    let (mut grid, _) = grid_of(&view, &theme);
    let menu = |grid: &mut Buffer| grid.set_string(4, 1, "menu", Style::default().bg(BLUE));
    let band = band_of(&mut grid, menu);
    let (quads, top) = paint_view(&grid, &[band], &[], (&[], &panes, &lists));
    assert_eq!(
        fills(&quads, (0, 0, 200)),
        [(top + 18, 18)],
        "the menu, unstretched"
    );
    let row = theme.colors.selection;
    let ratatui::style::Color::Rgb(r, g, b) = row else {
        panic!("the cyber theme's selection is a color: {row:?}");
    };
    assert!(
        fills(&quads, (r, g, b)).contains(&(top + 36, 36)),
        "the highlighted step under it, stretched from its view"
    );
}
