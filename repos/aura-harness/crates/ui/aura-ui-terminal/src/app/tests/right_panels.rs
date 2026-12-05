//! Every list of the right side and the Record panel, filled with more
//! rows than fit, for the tests that work the pointer over each of them.

use super::wheel_every_list::{app, fill_records, fill_side, List};
use super::*;
use crate::app::{RecordsTab, SidePanelTab};
use ratatui::buffer::Buffer;

/// Every list of the side panel, with and without a channel open, and of
/// the Record panel, filled with more rows than fit.
pub(super) fn right_panels() -> Vec<(App, List)> {
    let dir = tempfile::tempdir().unwrap();
    let mut lists = Vec::new();
    for channel in [false, true] {
        let icon = SidePanelTab::icon_tab(channel);
        for &tab in SidePanelTab::tabs(channel).iter().chain(icon.as_ref()) {
            let (mut app, _rx) = app(channel);
            let mut list = fill_side(&mut app, tab, dir.path());
            list.name = format!("{} (channel open: {channel})", list.name);
            lists.push((app, list));
        }
    }
    for tab in RecordsTab::ALL {
        let (mut app, _rx) = app(false);
        let list = fill_records(&mut app, tab);
        lists.push((app, list));
    }
    lists
}

/// The screen `app` draws, 140 columns by 30 rows, as a front end does.
pub(super) fn screen(app: &mut App) -> Buffer {
    let backend = ratatui::backend::TestBackend::new(140, 30);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &crate::Theme::cyber()))
        .unwrap()
        .buffer
        .clone()
}

/// The symbols `buffer` holds in `area`, a line per row: what is drawn,
/// whatever its colors.
pub(super) fn symbols(buffer: &Buffer, area: Rect) -> Vec<String> {
    (area.top()..area.bottom())
        .map(|y| {
            (area.left()..area.right())
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

/// Send `kind` at `(column, row)`.
pub(super) fn pointer(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(mouse(kind, column, row));
}

/// A drag's panel, the cell it starts on and the cell it ends on.
pub(super) type Drag = (Pane, (u16, u16), (u16, u16));

/// Where a drag selects in the panel drawn in `area`: the panel, a cell
/// to press on, and a cell two rows from it in the same rows. The press
/// is on a row or a link where the panel has one, which clicks when the
/// button comes up, else on text no click acts on; never on a tab, a
/// button or a heading, which act on the press.
pub(super) fn select_cells(app: &App, area: Rect) -> Option<Drag> {
    let held = |target: &crate::app::panel_input::PanelTarget| {
        use crate::app::panel_input::{ItemPart, TargetKind};
        matches!(
            target.kind,
            TargetKind::Item {
                part: ItemPart::Row,
                ..
            } | TargetKind::Link { .. }
        )
    };
    let cells = || {
        (area.top()..area.bottom()).flat_map(move |y| {
            (area.left() + 3..area.right().saturating_sub(3)).map(move |x| (x, y))
        })
    };
    let on_row = cells().find(|&(x, y)| {
        app.panel_target_at(x, y).is_some_and(|t| held(&t)) && pair(app, (x, y)).is_some()
    });
    let at = on_row.or_else(|| {
        cells().find(|&(x, y)| app.panel_target_at(x, y).is_none() && pair(app, (x, y)).is_some())
    })?;
    let (pane, to) = pair(app, at)?;
    Some((pane, at, to))
}

/// The panel at `from` and a cell two rows down or up from it in the same
/// rows: those the panel scrolls, else its text.
fn pair(app: &App, (x, y): (u16, u16)) -> Option<(Pane, (u16, u16))> {
    let pane = app
        .panel_at(x, y)
        .filter(|p| matches!(p, Pane::Side | Pane::Records))?;
    let at = ratatui::layout::Position::new(x, y);
    let rows = match app.scroll_view_at(pane, at) {
        Some((rows, _)) => rows,
        None => app.selectable_area(pane).filter(|area| area.contains(at))?,
    };
    let down = (y + 2 < rows.bottom()).then_some(y + 2);
    let up = y.checked_sub(2).filter(|&up| up >= rows.y);
    Some((pane, (x, down.or(up)?)))
}
