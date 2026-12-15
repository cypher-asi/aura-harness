//! The pointer on a list drawn at its taller pitch picks the row painted
//! under it, not the one the plain grid has there.

use super::*;

/// The agent on grid row `y` of `band`, as the window shows it: `a01`
/// for `Agent 01`.
fn agent_on(stage: &Stage, band: &aura_ui_terminal::ListBand, y: u16) -> String {
    let columns = usize::from(band.columns.start)..usize::from(band.columns.end);
    let row = stage.shell.shown_row(y);
    let text: String = row
        .get(columns)
        .unwrap_or_default()
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect();
    let number = text
        .split_whitespace()
        .skip_while(|word| *word != "Agent")
        .nth(1);
    number.map_or_else(|| panic!("no agent on {text:?}"), |n| format!("a{n}"))
}

/// Twelve agents, each its own project, `a00` on screen.
fn twelve_agents(stage: &mut Stage) {
    use aura_ui::events::AgentSummary;
    let agents = (0..12)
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

/// The first list band of the tab in front.
pub(super) fn first_band(stage: &Stage) -> aura_ui_terminal::ListBand {
    let tui = &stage.shell.tabs.front().tui;
    let band = tui.list_bands().first().cloned();
    band.expect("the list is a band")
}

/// The window point low on row `k` of `band`, as it is painted.
pub(super) fn low_on(stage: &Stage, band: &aura_ui_terminal::ListBand, k: u16) -> Point {
    let shell = &stage.shell;
    let (cell, origin) = (
        shell.metrics.cell,
        shell.metrics.origin(shell.grid_area(), shell.cols),
    );
    let bar = tab_bar::height(&shell.metrics);
    let grid = (shell.cells.as_slice(), usize::from(shell.cols));
    let (top, next) = crate::paint::band_row_span(band, shell.metrics, grid, k);
    let band_top = origin.y + bar + f32::from(band.rows.start) * cell.height;
    Point::new(
        origin.x + (f32::from(band.columns.start) + 8.0) * cell.width,
        band_top + top + (next - top) * 0.9,
    )
}

#[test]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn a_click_low_on_a_taller_list_row_opens_the_agent_drawn_there() {
    let mut stage = stage();
    twelve_agents(&mut stage);
    let band = first_band(&stage);
    assert!(
        f32::from(band.tall) > stage.shell.metrics.cell.height,
        "rows are taller"
    );
    // The sixth row the list drew under its search row (the band's row
    // 0), the agent under the third project's header (projects follow
    // each other with no blank row), near its bottom: on the plain grid
    // that pixel is on a lower row.
    let k = 6;
    let id = agent_on(&stage, &band, band.rows.start + k);
    let at = low_on(&stage, &band, k);
    let shell = &stage.shell;
    let origin = shell.metrics.origin(shell.grid_area(), shell.cols);
    let bar = tab_bar::height(&shell.metrics);
    assert_ne!(
        ((at.y - origin.y - bar) / shell.metrics.cell.height) as u16,
        band.rows.start + k,
        "the plain grid would put it elsewhere"
    );
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    assert_eq!(stage.shell.tabs.front().tui.active_agent_id(), id);
}

#[test]
fn a_channel_dragged_by_pixels_lands_on_the_taller_row_under_the_pointer() {
    use aura_ui::events::ChannelSummary;
    use aura_ui_terminal::{AgentsTab, PaneTab};

    let mut stage = stage();
    let channels = ["a", "b", "c", "d"]
        .map(|id| ChannelSummary {
            id: id.to_string(),
            slug: id.to_string(),
            ..ChannelSummary::default()
        })
        .to_vec();
    stage.shell.commands([UiCommand::SetChannels(channels)]);
    stage
        .shell
        .tabs
        .front_mut()
        .tui
        .select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage.draw();
    let band = first_band(&stage);
    // The band's row 0 is the search row: the channels start under it.
    stage.shell.pointer_moved(low_on(&stage, &band, 1));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.pointer_moved(low_on(&stage, &band, 3));
    assert!(stage.shell.tabs.front().tui.list_dragging());
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Grabbing);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let order = stage.shell.tabs.front().tui.last_selection().channel_order;
    assert_eq!(order, ["b", "c", "a", "d"], "a, onto the third row drawn");
}
