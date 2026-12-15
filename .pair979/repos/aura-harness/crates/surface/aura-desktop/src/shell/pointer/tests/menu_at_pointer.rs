//! A right-click menu opens with its corner at the pointer, as the
//! window paints it: in lists drawn taller than their cells, on a display
//! of another scale, in a scrolled list and against the window's edges,
//! where it moves to stay whole.

use super::taller_rows::{first_band, low_on};
use super::*;
use crate::geom::Size;
use aura_ui::events::{AgentSummary, ChannelSummary};
use aura_ui_terminal::AgentsTab;

/// The open menu's card, `[left, top, right, bottom]` in the grid's
/// pixels, below the tab bar.
fn card(stage: &Stage) -> [f32; 4] {
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let cards = (stage.shell.painter.overlay()).menu_cards(origin, cell, area.height);
    assert_eq!(cards.len(), 1, "one menu is painted: {cards:?}");
    cards[0].1
}

/// Right-press and let go at window point `at`, then draw.
fn right_click(stage: &mut Stage, at: Point) {
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    stage.draw();
}

/// The menu's card is whole in the window, off the pointer at window
/// point `at`, and has an edge at most a cell and a half from it across
/// and up or down, which is how close cells can put it.
fn assert_beside_pointer(stage: &Stage, at: Point) -> [f32; 4] {
    let [left, top, right, bottom] = card(stage);
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let bar = tab_bar::height(&stage.shell.metrics);
    let (x, y) = (at.x, at.y - bar);
    let shown = format!("card {:?}, pointer {x} {y}", [left, top, right, bottom]);
    assert!(left >= 0.0 && right <= area.width, "inside across: {shown}");
    assert!(top >= 0.0 && bottom <= area.height, "inside down: {shown}");
    let across = (left - x).max(x - right).max(0.0);
    assert!(across <= cell.width + 1.0, "beside the pointer: {shown}");
    let down = (top - y).abs().min((y - bottom).abs());
    assert!(down <= cell.height * 1.5 + 1.0, "under or over it: {shown}");
    assert!(
        y < top || y > bottom,
        "it leaves the pointer clear: {shown}"
    );
    [left, top, right, bottom]
}

/// CHANNELS listing `a` and `b`, drawn.
fn two_channels(stage: &mut Stage) {
    let channels = ["a", "b"]
        .map(|id| ChannelSummary {
            id: id.to_string(),
            slug: id.to_string(),
            ..ChannelSummary::default()
        })
        .to_vec();
    stage.shell.commands([UiCommand::SetChannels(channels)]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage.draw();
}

/// A right click low on the empty part of CHANNELS, far under its two
/// channels: the list's menu ("New group") opens where the pointer is,
/// though the list row its pixel is on is many grid rows higher.
fn new_group_at_the_pointer(stage: &mut Stage) {
    two_channels(stage);
    let band = first_band(stage);
    let k = band.shown.saturating_sub(2);
    let at = low_on(stage, &band, k);
    let bar = tab_bar::height(&stage.shell.metrics);
    let in_grid = Point::new(at.x, at.y - bar);
    let plain = stage.shell.painted_cell(in_grid);
    assert!(
        plain.y >= band.rows.start + k + 3,
        "the row drawn there is far above the plain cell: {plain:?}, row {}",
        band.rows.start + k
    );
    right_click(stage, at);
    assert!(stage.shell.text().contains("New group"));
    let [left, top, ..] = assert_beside_pointer(stage, at);
    let cell = stage.shell.metrics.cell;
    assert!((left - at.x).abs() <= cell.width + 1.0, "its left edge");
    assert!(top >= at.y - bar, "below the pointer");
}

#[test]
fn the_new_group_menu_opens_at_the_pointer_low_in_channels() {
    let mut stage = stage();
    new_group_at_the_pointer(&mut stage);
}

#[test]
fn the_new_group_menu_opens_at_the_pointer_on_a_display_scaled_twice() {
    let mut stage = stage();
    stage
        .shell
        .resized(Size::new(1320.0 * 2.0, 860.0 * 2.0), 2.0);
    stage.draw();
    new_group_at_the_pointer(&mut stage);
}

/// `count` agents, each its own project, the first on screen, drawn.
fn agents(stage: &mut Stage, count: usize) {
    let agents = (0..count)
        .map(|n| AgentSummary {
            id: format!("a{n:02}"),
            name: format!("Agent {n:02}"),
            zns_id: format!("0://terminal/a{n:02}"),
            ..AgentSummary::default()
        })
        .collect();
    stage.shell.commands([
        UiCommand::SetAgents(agents),
        UiCommand::SetActiveAgent("a00".to_string()),
    ]);
    stage.draw();
}

/// The text of `band`'s rows as the window shows them.
fn band_text(stage: &Stage, band: &aura_ui_terminal::ListBand) -> String {
    let text = stage.shell.text();
    let columns = usize::from(band.columns.start)..usize::from(band.columns.end);
    (text.lines())
        .skip(usize::from(band.rows.start))
        .take(usize::from(band.rows.end - band.rows.start))
        .map(|line| line.chars().skip(columns.start).take(columns.len()))
        .map(String::from_iter)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_menu_low_in_a_scrolled_projects_list_opens_at_the_pointer() {
    let mut stage = stage();
    agents(&mut stage, 40);
    let before = band_text(&stage, &first_band(&stage));
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.panel_wheel(Pane::Agents, 12.0);
    stage.draw();
    let band = first_band(&stage);
    assert_ne!(band_text(&stage, &band), before, "the list scrolled");
    let k = band.shown.saturating_sub(4);
    let at = low_on(&stage, &band, k);
    right_click(&mut stage, at);
    let text = stage.shell.text();
    assert!(
        text.contains("Archive") || text.contains("Add agent"),
        "{text}"
    );
    assert_beside_pointer(&stage, at);
}

#[test]
fn a_menu_on_the_lowest_row_opens_above_the_pointer_and_stays_whole() {
    let mut stage = stage();
    agents(&mut stage, 40);
    let band = first_band(&stage);
    let rows = stage.shell.rows;
    let at = low_on(&stage, &band, band.shown - 1);
    right_click(&mut stage, at);
    let bar = tab_bar::height(&stage.shell.metrics);
    let plain = stage.shell.painted_cell(Point::new(at.x, at.y - bar));
    assert!(plain.y + 8 > rows, "no room for the card below: {plain:?}");
    let [_, _, _, bottom] = assert_beside_pointer(&stage, at);
    assert!(bottom < at.y - bar, "above the pointer");
}

#[test]
fn a_menu_at_the_window_right_edge_moves_left_and_stays_whole() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    if stage.chat().area.right() + 1 < stage.shell.cols {
        // The right column is out: put it away, so the chat meets the edge.
        stage.click(Hit::SideToggle, MouseButton::Left);
        while stage.shell.dirty() {
            stage.now += Duration::from_millis(16);
            stage.draw();
        }
    }
    let chat = stage.chat().area;
    assert!(
        chat.right() + 1 >= stage.shell.cols,
        "the chat meets the edge: {chat:?}"
    );
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    let x = origin.x + (f32::from(chat.right()) - 2.5) * cell.width;
    let y = origin.y + (f32::from(chat.y + chat.height / 3) + 0.5) * cell.height;
    let at = Point::new(x, y + bar);
    right_click(&mut stage, at);
    let [_, _, right, _] = assert_beside_pointer(&stage, at);
    let edge = origin.x + f32::from(stage.shell.cols) * cell.width;
    assert!(
        (right - edge).abs() <= 1.0,
        "flush with the edge: {right} {edge}"
    );
}
