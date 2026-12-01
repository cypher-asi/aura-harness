use super::*;
use aura_ui_terminal::components::{CellState, StatusIcon};
use aura_ui_terminal::view::{ListItem, ListView};
use aura_ui_terminal::{PaneTab, SidePanelTab};
use ratatui::layout::Rect;

/// One step of TRACE in a panel at column 4, row 2, its rows inside the
/// borders from row 3.
fn view(theme: &Theme) -> PaneView {
    PaneView {
        tab: PaneTab::Side(SidePanelTab::Trace),
        panel: Rect::new(4, 2, 32, 8),
        rows: Rect::new(5, 3, 30, 2),
        list: ListView {
            items: vec![ListItem {
                state: CellState::Normal,
                depth: 0,
                icon: StatusIcon::new("✓", theme.colors.success),
                name: "Read the file".into(),
                detail: None,
                end: Some("#3".into()),
            }],
            first: 0,
            total: 1,
            note: None,
        },
    }
}

#[test]
fn a_list_keeps_its_rows_where_the_grid_has_them() {
    let theme = Theme::by_name("cyber");
    let list = PanelList::new(&view(&theme), 40, &theme);
    let text = |cells: &[Cell]| cells.iter().map(Cell::symbol).collect::<String>();
    let row = list.row(3, 40).expect("its first row");
    assert!(
        text(row).starts_with("      ✓  Read the file"),
        "{:?}",
        text(row)
    );
    assert_eq!(list.content(3).first().map(|run| run.start), Some(9));
    assert_eq!(text(list.row(4, 40).expect("its second row")).trim(), "");
    assert!(list.row(2, 40).is_none(), "above it");
    assert!(list.row(5, 40).is_none(), "under the rows it was drawn in");
    assert!(list.row(3, 39).is_none(), "in a grid of another width");
    assert!(list.content(7).is_empty());
}

#[test]
fn a_list_holds_the_pieces_of_its_band_inside_its_borders() {
    let theme = Theme::by_name("cyber");
    let list = PanelList::new(&view(&theme), 40, &theme);
    let band = ListBand::new(4..36, 3..9, (2, 27));
    assert!(list.holds(&band, &(5..35)));
    assert!(list.holds(&band, &(8..12)), "a piece cut at a menu's edge");
    assert!(!list.holds(&band, &(4..5)), "its left border");
    assert!(!list.holds(&band, &(35..36)), "its right border");
    let other = ListBand::new(4..36, 2..9, (2, 27));
    assert!(!list.holds(&other, &(5..35)), "another list's band");
}
