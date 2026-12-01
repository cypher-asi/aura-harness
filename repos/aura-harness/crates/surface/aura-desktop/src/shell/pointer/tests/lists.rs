use super::*;

/// The window point at the middle of cell `(col, row)` of the grid.
fn cell_point(stage: &Stage, col: u16, row: u16) -> Point {
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    Point::new(
        origin.x + (f32::from(col) + 0.5) * cell.width,
        origin.y + (f32::from(row) + 0.5) * cell.height + bar,
    )
}

#[test]
fn the_wheel_over_the_agents_list_scrolls_it_and_switches_no_agent() {
    use aura_ui::events::AgentSummary;

    let mut stage = stage();
    let agents = (0..40)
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
    let agents = {
        let tui = &stage.shell.tabs.front().tui;
        let pane = tui.pane_chrome().iter().find(|c| c.pane == Pane::Agents);
        pane.expect("the agents panel has a bar").area
    };
    let (selected, scroll) = {
        let tui = &stage.shell.tabs.front().tui;
        (tui.selected_agent(), tui.agents_scroll())
    };

    let middle = cell_point(
        &stage,
        agents.x + agents.width / 2,
        agents.y + agents.height / 2,
    );
    stage.shell.pointer_moved(middle);
    for _ in 0..3 {
        stage
            .shell
            .wheel(MouseScrollDelta::LineDelta(0.0, -1.0), stage.now);
        stage.draw();
    }
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.selected_agent(), selected, "the highlight stays");
    assert_eq!(tui.active_agent_id(), "a00", "no other agent opens");
    assert!(tui.agents_scroll() > scroll, "the list scrolled");
}

#[test]
fn a_click_that_folds_an_agent_turns_its_chevron_over_the_next_frames() {
    use aura_ui::events::AgentSummary;

    let mut stage = stage();
    let agents = [("a0", 0), ("a1", 1)]
        .map(|(id, depth)| AgentSummary {
            id: id.to_string(),
            name: format!("Agent {id}"),
            zns_id: format!("0://terminal/{id}"),
            depth,
            ..AgentSummary::default()
        })
        .to_vec();
    stage.shell.commands([
        UiCommand::SetAgents(agents),
        UiCommand::SetActiveAgent("a0".to_string()),
    ]);
    stage.draw();
    let cols = usize::from(stage.shell.cols);
    let rows: Vec<String> = (stage.shell.cells.chunks(cols))
        .map(|row| row.iter().map(ratatui::buffer::Cell::symbol).collect())
        .collect();
    let row = rows.iter().position(|text| text.contains("Agent a0"));
    let row = row.expect("a0 is listed");
    let on_row = &stage.shell.cells[row * cols..(row + 1) * cols];
    let col = on_row.iter().position(|cell| cell.symbol() == "▾");
    let col = col.expect("a0 is open over the agent it spawned");
    let at = row * cols + col;
    let shown = |stage: &Stage| stage.shell.cells[at].symbol().to_string();

    let (col, row) = (u16::try_from(col).unwrap(), u16::try_from(row).unwrap());
    stage.shell.pointer_moved(cell_point(&stage, col, row));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let turned = |degrees: f32| crate::shapes::chevron(degrees).to_string();
    assert_eq!(shown(&stage), turned(90.0), "it starts from pointing down");
    stage.now += Duration::from_millis(50);
    stage.draw();
    assert!(stage.shell.dirty(), "frames keep coming while it turns");
    assert_eq!(
        shown(&stage),
        turned(26.0),
        "most of the way round at a third"
    );
    stage.now += Duration::from_millis(150);
    stage.draw();
    assert_eq!(shown(&stage), "▸", "folded");
    assert!(!stage.shell.dirty(), "and the frames stop");
}

/// The agent on grid row `y` of `band`, as the panels drew it: `a01` for
/// `Agent 01`.
fn agent_on(band: &aura_ui_terminal::ListBand, y: u16) -> String {
    let text: String = band
        .row(y)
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

#[test]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn a_click_low_on_a_taller_list_row_opens_the_agent_drawn_there() {
    let mut stage = stage();
    twelve_agents(&mut stage);
    let band = {
        let tui = &stage.shell.tabs.front().tui;
        tui.list_bands()
            .first()
            .cloned()
            .expect("the agents list is a band")
    };
    let tall = f32::from(band.tall);
    assert!(tall > stage.shell.metrics.cell.height, "rows are taller");
    // The fifth row the list drew, the agent under the second project's
    // header, near its bottom: on the plain grid that pixel is on a
    // lower row.
    let k = 4;
    let id = agent_on(&band, band.rows.start + k);
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    let top = origin.y + bar + f32::from(band.rows.start) * cell.height;
    let at = Point::new(
        origin.x + (f32::from(band.columns.start) + 8.0) * cell.width,
        top + f32::from(k) * tall + tall * 0.9,
    );
    assert_ne!(
        ((at.y - origin.y - bar) / cell.height) as u16,
        band.rows.start + k,
        "the plain grid would put it elsewhere"
    );
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    assert_eq!(stage.shell.tabs.front().tui.active_agent_id(), id);
}

/// The window point low on row `k` of `band`, where the plain grid would
/// put another row.
fn low_on(stage: &Stage, band: &aura_ui_terminal::ListBand, k: u16) -> Point {
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    let top = origin.y + bar + f32::from(band.rows.start) * cell.height;
    let tall = f32::from(band.tall);
    Point::new(
        origin.x + (f32::from(band.columns.start) + 8.0) * cell.width,
        top + f32::from(k) * tall + tall * 0.9,
    )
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
    let band = {
        let tui = &stage.shell.tabs.front().tui;
        tui.list_bands()
            .first()
            .cloned()
            .expect("CHANNELS is a band")
    };
    stage.shell.pointer_moved(low_on(&stage, &band, 0));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.pointer_moved(low_on(&stage, &band, 2));
    assert!(stage.shell.tabs.front().tui.list_dragging());
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Grabbing);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let order = stage.shell.tabs.front().tui.last_selection().channel_order;
    assert_eq!(order, ["b", "c", "a", "d"], "a, onto the third row drawn");
}
