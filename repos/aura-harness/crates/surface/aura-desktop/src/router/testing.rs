//! Working a tab's UI as the pointer would, for the tests here and the
//! shell's.

use aura_ui_terminal::App;
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

/// `tui`, drawn 120 columns by 30 rows, a line per row.
pub fn screen(tui: &mut App) -> Vec<String> {
    use ratatui::{backend::TestBackend, Terminal};
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("never fails");
    let theme = aura_ui_terminal::Theme::cyber();
    terminal
        .draw(|frame| aura_ui_terminal::render(frame, tui, &theme))
        .expect("a test backend draws");
    let buffer = terminal.backend().buffer();
    painted(&buffer.content, buffer.area.width, tui.pane_views())
}

/// The grid `cells`, `cols` wide, as the window paints it, a line per
/// row: a hosted side panel's rows are blank in the grid and drawn from
/// its view, so its words are read from `views` there. What was drawn
/// over those rows afterwards (a menu) stays, as the window shows it.
pub fn painted(
    cells: &[ratatui::buffer::Cell],
    cols: u16,
    views: &[aura_ui_terminal::view::PaneView],
) -> Vec<String> {
    let width = usize::from(cols.max(1));
    let mut rows: Vec<Vec<(bool, String)>> = cells
        .chunks(width)
        .map(|row| {
            row.iter()
                .map(|cell| (is_blank(cell), cell.symbol().to_string()))
                .collect()
        })
        .collect();
    let theme = aura_ui_terminal::Theme::by_name("cyber");
    for view in views {
        let (buffer, _) = view.draw(cols, &theme);
        for k in 0..view.rows.height {
            let Some(row) = rows.get_mut(usize::from(view.rows.y + k)) else {
                continue;
            };
            for x in view.rows.x..view.rows.right() {
                let slot = row.get_mut(usize::from(x));
                if let (Some((true, slot)), Some(cell)) = (slot, buffer.cell((x, k))) {
                    cell.symbol().clone_into(slot);
                }
            }
        }
    }
    rows.into_iter()
        .map(|row| row.into_iter().map(|(_, symbol)| symbol).collect())
        .collect()
}

/// Whether `cell` is as a hosted panel's rows are left: reset, nothing
/// drawn in it since.
fn is_blank(cell: &ratatui::buffer::Cell) -> bool {
    let mut plain = cell.clone();
    plain.set_skip(false);
    plain == ratatui::buffer::Cell::default()
}

/// The cell where `text` first shows in `rows`.
pub fn cell_of(rows: &[String], text: &str) -> (u16, u16) {
    let row = rows
        .iter()
        .position(|row| row.contains(text))
        .unwrap_or_else(|| panic!("no {text}:\n{}", rows.join("\n")));
    let line = &rows[row];
    let column = line[..line.find(text).unwrap_or(0)].chars().count();
    (
        u16::try_from(column).expect("on screen"),
        u16::try_from(row).expect("on screen"),
    )
}

pub fn click(tui: &mut App, button: MouseButton, (column, row): (u16, u16)) {
    tui.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(button),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

/// Right-click `name` in the projects list of `tui`, then pick
/// `entry` from its "Move to workspace".
pub fn pick_move(tui: &mut App, name: &str, entry: &str) {
    let rows = screen(tui);
    click(tui, MouseButton::Right, cell_of(&rows, name));
    let rows = screen(tui);
    click(tui, MouseButton::Left, cell_of(&rows, "Move to workspace"));
    let rows = screen(tui);
    click(tui, MouseButton::Left, cell_of(&rows, entry));
}
