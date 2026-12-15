use super::*;
use ratatui::layout::Position;
use ratatui::style::Color;
use unicode_width::UnicodeWidthStr;

mod hosted;
mod sizing;

fn screen() -> Rect {
    Rect::new(0, 0, 80, 24)
}

fn rows(labels: &[&str]) -> Vec<MenuRow> {
    labels.iter().map(|&label| MenuRow::new(label)).collect()
}

/// The lines of a menu of `rows` at the width it asks for.
fn lines_of(rows: &[MenuRow], selected: usize, icons: bool) -> Vec<Line<'static>> {
    let inner = fit::natural_inner(rows);
    menu_lines(rows, inner, (selected, icons), &Theme::cyber())
}

fn text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

#[test]
fn a_menu_opens_below_and_right_of_the_cell_clicked() {
    let area = place_menu(Position::new(10, 5), screen(), &rows(&["Open", "Delete"]));
    // Short labels: the least width inside, then the border.
    let width = u16::try_from(look::MIN_WIDTH + 2).unwrap();
    assert_eq!(area, Rect::new(10, 6, width, 4));
}

#[test]
fn a_menu_moves_left_and_up_to_stay_on_screen() {
    let items = rows(&["Open", "Delete"]);
    let area = place_menu(Position::new(78, 22), screen(), &items);
    assert_eq!(area.right(), 80, "moved left: {area:?}");
    assert_eq!(area.bottom(), 22, "drawn above the cell: {area:?}");
}

#[test]
fn a_submenu_goes_right_of_the_menu_else_left_else_over_it() {
    let entries = rows(&["Workspace 2"]);
    let menu = Rect::new(10, 4, 12, 5);
    let right = place_submenu(menu, 6, screen(), &entries);
    assert_eq!((right.x, right.y), (menu.right(), 5));
    let at_edge = Rect::new(60, 4, 15, 5);
    let left = place_submenu(at_edge, 6, screen(), &entries);
    assert_eq!(left.right(), at_edge.x);
    let narrow = Rect::new(0, 0, 20, 10);
    let over = place_submenu(Rect::new(2, 1, 15, 4), 2, narrow, &entries);
    assert_eq!(over.right(), narrow.right());
}

#[test]
fn a_submenu_moves_up_to_stay_on_screen() {
    let entries = rows(&["a", "b", "c", "d"]);
    let area = place_submenu(Rect::new(0, 15, 10, 8), 22, screen(), &entries);
    assert_eq!(area.bottom(), 24);
}

#[test]
fn the_pointer_finds_the_row_inside_the_border() {
    let area = Some(Rect::new(10, 6, 11, 4));
    assert_eq!(row_at(area, 2, 11, 7), Some(0));
    assert_eq!(row_at(area, 2, 19, 8), Some(1));
    assert_eq!(
        row_at(area, 2, 10, 7),
        Some(0),
        "the frame's side, full bleed"
    );
    assert_eq!(row_at(area, 2, 20, 8), Some(1), "the right side");
    assert_eq!(row_at(area, 2, 21, 8), None, "past the frame");
    assert_eq!(row_at(area, 2, 11, 6), None, "the top border");
    assert_eq!(row_at(area, 1, 11, 8), None, "past the last row");
    assert_eq!(row_at(None, 2, 11, 7), None);
}

#[test]
fn keys_move_the_highlight_and_wrap_at_the_ends() {
    assert_eq!(step(0, 3, MenuStep::Up), 2);
    assert_eq!(step(2, 3, MenuStep::Down), 0);
    assert_eq!(step(1, 3, MenuStep::Down), 2);
    assert_eq!(step(1, 3, MenuStep::First), 0);
    assert_eq!(step(0, 3, MenuStep::Last), 2);
    assert_eq!(step(0, 0, MenuStep::Down), 0);
}

#[test]
fn a_row_with_a_submenu_ends_in_the_mark_and_rows_are_one_width() {
    let items = vec![MenuRow::new("Rename"), MenuRow::submenu("Move to group")];
    let texts: Vec<String> = lines_of(&items, 0, false).iter().map(text).collect();
    assert!(texts[1].ends_with("›  "), "{texts:?}");
    assert_eq!(texts[0].width(), texts[1].width());
    assert_eq!(row_y(Rect::new(3, 4, 10, 4), 1), 6);
}

#[test]
fn a_hosted_submenu_mark_takes_the_glyphs_cell_and_nothing_else_moves() {
    let items = vec![MenuRow::new("Rename"), MenuRow::submenu("Move to group")];
    let texts = |icons| -> Vec<String> { lines_of(&items, 1, icons).iter().map(text).collect() };
    let (plain, hosted) = (texts(false), texts(true));
    assert_eq!(plain[0], hosted[0]);
    let mark = Icon::Submenu;
    assert_eq!(plain[1].replace(mark.fallback(), mark.hosted()), hosted[1]);
    assert_eq!(plain[1].width(), hosted[1].width());
    assert!(
        hosted[1].ends_with(&format!("{}  ", mark.hosted())),
        "the padding after it"
    );
}

#[test]
fn rows_read_in_two_tiers_and_the_highlight_is_lit_across() {
    let theme = Theme::cyber();
    let colors = &theme.colors;
    let entries = vec![
        MenuRow::with_detail("Workspace 1", "  notes / cc"),
        MenuRow::new("New workspace"),
    ];
    let lines = lines_of(&entries, 1, false);
    let spans: Vec<(String, Option<Color>)> = lines[0]
        .spans
        .iter()
        .map(|span| (span.content.to_string(), span.style.fg))
        .collect();
    assert_eq!(
        spans,
        [
            ("  Workspace 1".to_string(), Some(colors.list_primary)),
            ("  notes / cc  ".to_string(), Some(colors.list_secondary)),
        ]
    );
    assert!(lines[1]
        .spans
        .iter()
        .all(|span| span.style.bg == Some(colors.surface_hover)));
    assert!(lines[0]
        .spans
        .iter()
        .all(|span| span.style.bg != Some(colors.surface_hover)));
}

#[test]
fn the_keys_pass_over_disabled_rows() {
    let off = |index: usize| index == 1 || index == 2;
    assert_eq!(step_over(0, 4, MenuStep::Down, off), 3);
    assert_eq!(step_over(3, 4, MenuStep::Up, off), 0);
    assert_eq!(step_over(3, 4, MenuStep::Down, off), 0, "wraps");
    assert_eq!(step_over(3, 4, MenuStep::First, |i| i == 0), 1);
    assert_eq!(step_over(0, 4, MenuStep::Last, |i| i == 3), 2);
    assert_eq!(step_over(0, 2, MenuStep::Down, |_| true), 1, "all off");
}

#[test]
fn a_disabled_row_reads_faint_and_is_never_lit() {
    let theme = Theme::cyber();
    let colors = &theme.colors;
    let entries = vec![MenuRow::new("Cut").disabled(true), MenuRow::new("Paste")];
    let lines = lines_of(&entries, 0, false);
    assert!(lines[0]
        .spans
        .iter()
        .all(|span| span.style.fg == Some(colors.faint)
            && span.style.bg != Some(colors.surface_hover)));
    assert!(lines[1]
        .spans
        .iter()
        .all(|span| span.style.fg != Some(colors.faint)));
}

/// `rows` drawn in a menu at the top left of a 20 × 6 screen, row
/// `selected` lit, the frame hosted or not.
fn drawn(rows: &[MenuRow], selected: usize, frame: bool) -> (ratatui::buffer::Buffer, Rect) {
    let theme = Theme::cyber();
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(20, 6)).unwrap();
    let area = place_menu(Position::new(0, 0), Rect::new(0, 0, 20, 6), rows);
    let hosting = MenuHosting {
        icons: false,
        frame,
    };
    terminal
        .draw(|f| render_menu(f, area, rows, (selected, hosting), &theme))
        .unwrap();
    (terminal.backend().buffer().clone(), area)
}

#[test]
fn the_menu_is_a_card_with_rounded_corners_and_its_highlight_is_full_bleed() {
    let theme = Theme::cyber();
    let items = rows(&["Cut", "Paste"]);
    let (buffer, area) = drawn(&items, 1, false);
    assert_eq!(buffer[(area.x, area.y)].symbol(), "╭");
    assert_eq!(buffer[(area.right() - 1, area.bottom() - 1)].symbol(), "╯");
    assert_eq!(
        buffer[(area.x, area.y)].fg,
        crate::design::card_border(&theme)
    );
    let lit = look::highlight(&theme);
    for x in area.x..area.right() {
        assert_eq!(buffer[(x, area.y + 2)].bg, lit, "lit edge to edge at {x}");
        assert_eq!(
            buffer[(x, area.y + 1)].bg,
            look::fill(&theme),
            "the card at {x}"
        );
    }
}

#[test]
fn a_hosted_frame_is_the_popup_edges_and_a_disabled_row_is_never_lit() {
    let theme = Theme::cyber();
    let items = vec![MenuRow::new("Cut").disabled(true), MenuRow::new("Paste")];
    let (buffer, area) = drawn(&items, 0, true);
    let edge = aura_ui::popup::PopupEdge::TopLeft.hosted();
    assert_eq!(buffer[(area.x, area.y)].symbol(), edge);
    let row = area.y + 1;
    assert_ne!(buffer[(area.x, row)].bg, look::highlight(&theme));
}
