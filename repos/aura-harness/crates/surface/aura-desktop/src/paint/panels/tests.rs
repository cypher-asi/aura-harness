use super::*;
use aura_ui_terminal::components::{CellState, Info, StatusIcon};
use aura_ui_terminal::view::{BodyView, DocView, ListItem, ListRow, ListView, RowEnd};
use aura_ui_terminal::{PaneTab, SidePanelTab};
use ratatui::layout::{Position, Rect};
use ratatui::style::Modifier;

/// One step of TRACE in a panel at column 4, row 2, its rows inside the
/// borders from row 3.
fn view(theme: &Theme) -> PaneView {
    let icon = StatusIcon::new("✓", theme.colors.success);
    PaneView {
        tab: PaneTab::Side(SidePanelTab::Trace),
        panel: Rect::new(4, 2, 32, 8),
        rows: Rect::new(5, 3, 30, 2),
        pinned: None,
        body: BodyView::List(Box::new(ListView {
            rows: vec![ListRow::Item(ListItem {
                end: Some(RowEnd::Text("#3".into())),
                ..ListItem::new(CellState::Normal, icon, "Read the file")
            })],
            total: 1,
            ..ListView::default()
        })),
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

#[test]
fn a_selection_over_a_list_marks_its_cells_in_the_text_selection_colors() {
    let theme = Theme::by_name("cyber");
    let (fill, ink) = theme.colors.text_selection();
    let mut lists = vec![PanelList::new(&view(&theme), 40, &theme)];
    let before = lists[0].row(3, 40).expect("its first row").to_vec();
    let mut selection = Selection::new(Rect::new(5, 3, 30, 2), 0, Position::new(9, 3));
    selection.extend_to(Position::new(12, 3));
    highlight(&mut lists, &selection, &theme);
    let row = lists[0].row(3, 40).expect("its first row");
    let text: String = row[9..13].iter().map(Cell::symbol).collect();
    assert_eq!(text, "Read", "the text stays");
    for cell in &row[9..13] {
        assert_eq!((cell.fg, cell.bg), (fill, ink), "reversed: the fill behind");
        assert!(cell.modifier.contains(Modifier::REVERSED));
    }
    assert_eq!(row[..9], before[..9], "before the selection");
    assert_eq!(row[13..], before[13..], "after it");
}

#[test]
fn a_document_is_drawn_inside_its_padding_into_the_grids_row() {
    let theme = Theme::by_name("cyber");
    let mut info = Info::new(26, &theme).side_panel();
    info.section("MACHINE", None);
    let view = PaneView {
        body: BodyView::Document(DocView {
            doc: info.into_doc(),
            first: 0,
        }),
        ..view(&theme)
    };
    let list = PanelList::new(&view, 40, &theme);
    let grid: Vec<Cell> = (0..40).map(|_| Cell::new("x")).collect();
    let row = list.over(3, &grid).expect("its first row");
    let text: String = row.iter().map(Cell::symbol).collect();
    assert_eq!(text, format!("xxxxx{:30}xxxxx", "  MACHINE"));
    assert!(
        list.over(5, &grid).is_none(),
        "under the rows it was drawn in"
    );
    assert!(
        list.over(3, &grid[..39]).is_none(),
        "in a grid of another width"
    );
}
