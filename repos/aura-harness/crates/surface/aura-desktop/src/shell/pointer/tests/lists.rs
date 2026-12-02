use super::support::cell_point;
use super::*;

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
    let rows: Vec<String> = stage.shell.text().lines().map(String::from).collect();
    let row = rows.iter().position(|text| text.contains("Agent a0"));
    let row = row.expect("a0 is listed");
    let row = u16::try_from(row).unwrap();
    let on_row = stage.shell.shown_row(row);
    let col = on_row.iter().position(|cell| cell.symbol() == "▾");
    let col = u16::try_from(col.expect("a0 is open over the agent it spawned")).unwrap();
    let shown = |stage: &Stage| {
        let row = stage.shell.shown_row(row);
        row[usize::from(col)].symbol().to_string()
    };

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

#[test]
fn a_click_that_folds_an_agent_closes_its_list_as_the_chevron_turns() {
    let mut stage = stage();
    let (parent, child) = parent_over_child(&mut stage);
    let open = marks(&stage, child);
    assert!(!open.is_empty(), "the child is on screen");

    click_glyph(&mut stage, parent, "▾");
    stage.draw();
    assert_eq!(
        marks(&stage, child),
        open,
        "at the start of the turn the child is still in place"
    );

    stage.now += Duration::from_millis(50);
    stage.draw();
    assert_ne!(marks(&stage, child), open, "the child is closing");

    stage.now += Duration::from_millis(150);
    stage.draw();
    assert!(
        !stage.shell.text().contains("Agent a1"),
        "folded, the child is gone"
    );
    assert!(!stage.shell.dirty(), "and the frames stop");

    click_glyph(&mut stage, parent, "▸");
    stage.draw();
    let child = row_of(&stage, "Agent a1");
    let opening = marks(&stage, child);
    stage.now += Duration::from_millis(150);
    stage.draw();
    assert_ne!(marks(&stage, child), opening, "the child grows into place");
    assert!(stage.shell.text().contains("Agent a1"));
    assert!(!stage.shell.dirty(), "and the frames stop");
}

/// `a0` open over `a1`: the parent's row and the child's.
fn parent_over_child(stage: &mut Stage) -> (u16, u16) {
    use aura_ui::events::AgentSummary;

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
    (row_of(stage, "Agent a0"), row_of(stage, "Agent a1"))
}

/// The grid row whose shown text contains `needle`.
fn row_of(stage: &Stage, needle: &str) -> u16 {
    let row = stage
        .shell
        .text()
        .lines()
        .position(|text| text.contains(needle));
    u16::try_from(row.expect(needle)).unwrap()
}

/// A left click on `glyph` in grid row `row`.
fn click_glyph(stage: &mut Stage, row: u16, glyph: &str) {
    let on_row = stage.shell.shown_row(row);
    let col = on_row.iter().position(|cell| cell.symbol() == glyph);
    let col = u16::try_from(col.expect(glyph)).unwrap();
    stage.shell.pointer_moved(cell_point(stage, col, row));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
}

/// Quads whose center sits on grid row `y`, as `(y, h)`, ignoring a
/// scrollbar or a border that runs the whole panel.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn marks(stage: &Stage, y: u16) -> Vec<(i32, u32)> {
    let shell = &stage.shell;
    let metrics = shell.metrics;
    let bar = crate::tab_bar::height(&metrics);
    let origin = metrics.origin(shell.grid_area(), shell.cols);
    let grid = (bar + origin.y) as i32;
    let cell = metrics.cell.height as i32;
    let (top, bottom) = row_span(shell, grid, cell, y);
    let scene = shell.painter.scene();
    let mut found: Vec<(i32, u32)> = scene
        .quads
        .iter()
        .filter(|quad| on_row(quad, top, bottom, cell))
        .map(|quad| (quad.y, quad.h))
        .collect();
    found.sort_unstable();
    found
}

/// The painted top and bottom of grid row `y`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn row_span(shell: &crate::shell::Shell, grid: i32, cell: i32, y: u16) -> (i32, i32) {
    let plain = grid + i32::from(y) * cell;
    let Some(band) = shell.tabs.front().tui.list_bands().iter().find(|band| {
        band.rows.contains(&y) && (f32::from(band.tall) - shell.metrics.cell.height).abs() >= 0.5
    }) else {
        return (plain, plain + cell);
    };
    let k = y - band.rows.start;
    let rel = if k < band.shown {
        f32::from(k) * f32::from(band.tall)
    } else {
        f32::from(band.shown) * f32::from(band.tall)
            + f32::from(k - band.shown) * shell.metrics.cell.height
    };
    let next = if k + 1 < band.shown {
        f32::from(k + 1) * f32::from(band.tall)
    } else {
        f32::from(band.shown) * f32::from(band.tall)
            + f32::from(k + 1 - band.shown) * shell.metrics.cell.height
    };
    let band_top = plain - (f32::from(k) * shell.metrics.cell.height).round() as i32;
    (
        band_top + rel.round() as i32,
        band_top + next.round() as i32,
    )
}

/// Whether `quad` is a piece of one list row, centered between `top` and
/// `bottom`.
fn on_row(quad: &crate::scene::Quad, top: i32, bottom: i32, cell: i32) -> bool {
    if quad.h == 0 || quad.h > u32::try_from(cell).unwrap_or(u32::MAX).saturating_add(20) {
        return false;
    }
    let cy = quad.y + i32::try_from(quad.h / 2).unwrap_or(0);
    cy >= top && cy < bottom
}

#[test]
fn folding_the_chat_lists_turns_their_chevrons_and_moves_the_rows() {
    use aura_ui::events::{PlanView, QueuedItemView, TodoState, TodoView};

    let todo = |content: &str, state| TodoView {
        content: content.to_string(),
        state,
        assignee: None,
        task: None,
        proof: None,
    };
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([
        UiCommand::SetPlan(Some(PlanView {
            path: ".aura/plans/footer.plan.md".into(),
            name: "Fix the footer links".into(),
            todos: vec![todo("Write the lexer", TodoState::InProgress)],
            ..PlanView::default()
        })),
        UiCommand::SetTodos(vec![
            todo("Read the parser", TodoState::Completed),
            todo("Write the lexer", TodoState::InProgress),
        ]),
        UiCommand::SetQueue(vec![QueuedItemView {
            id: 1,
            text: "Fix the header too".into(),
            editable: true,
        }]),
    ]);
    stage.draw();

    // A dot opens nothing, so a click leaves it a dot.
    let item = row_of(&stage, "Write the lexer");
    click_glyph(&mut stage, item, "◐");
    stage.now += Duration::from_millis(50);
    stage.draw();
    let cells = stage.shell.shown_row(item);
    let folding = |symbol: &str| {
        symbol == "▸"
            || symbol == "▾"
            || symbol
                .chars()
                .any(|glyph| ('\u{10FE00}'..='\u{10FE2D}').contains(&glyph))
    };
    assert!(
        cells.iter().any(|cell| cell.symbol() == "◐"),
        "a to-do stays a dot"
    );
    assert!(
        cells.iter().all(|cell| !folding(cell.symbol())),
        "a dot does not turn"
    );
    let turned = |degrees: f32| crate::shapes::chevron(degrees).to_string();
    // The chat column shares its grid rows with the side panels, so the
    // chevron is the one just before the header's words.
    let glyph = |stage: &Stage, row: u16, needle: &str| {
        let cells = stage.shell.shown_row(row);
        let text: String = cells.iter().map(|cell| cell.symbol()).collect();
        let at = text.find(needle).unwrap_or(cells.len());
        cells[..at]
            .iter()
            .rev()
            .find(|cell| folding(cell.symbol()))
            .map(|cell| cell.symbol().to_string())
            .unwrap_or_default()
    };

    // Finished to-dos opens. The column reflows, so the header is found
    // again after the draw. The chevron leaves ▸ and the item under it moves.
    let history = row_of(&stage, "Finished to-dos");
    click_glyph(&mut stage, history, "▸");
    stage.draw();
    let history = row_of(&stage, "Finished to-dos");
    assert_eq!(
        glyph(&stage, history, "Finished"),
        turned(0.0),
        "the turn starts from pointing right"
    );
    let placed = |stage: &Stage| {
        let mut ys: Vec<i32> = stage
            .shell
            .painter
            .scene()
            .quads
            .iter()
            .map(|quad| quad.y)
            .collect();
        ys.sort_unstable();
        ys
    };
    let parked = placed(&stage);
    stage.now += Duration::from_millis(50);
    stage.draw();
    let history = row_of(&stage, "Finished to-dos");
    assert_eq!(
        glyph(&stage, history, "Finished"),
        turned(64.0),
        "part way open"
    );
    assert_ne!(placed(&stage), parked, "the rows under it move");
    stage.now += Duration::from_millis(150);
    stage.draw();
    assert_eq!(
        glyph(&stage, row_of(&stage, "Finished to-dos"), "Finished"),
        "▾"
    );

    // The queue header folds. Same turn, the other way.
    let queue = row_of(&stage, "queued");
    click_glyph(&mut stage, queue, "▾");
    stage.draw();
    let queue = row_of(&stage, "queued");
    assert_eq!(glyph(&stage, queue, "queued"), turned(90.0));
    let parked = placed(&stage);
    stage.now += Duration::from_millis(50);
    stage.draw();
    let queue = row_of(&stage, "queued");
    assert_eq!(
        glyph(&stage, queue, "queued"),
        turned(26.0),
        "part way shut"
    );
    assert_ne!(placed(&stage), parked, "the queued rows move");
    stage.now += Duration::from_millis(150);
    stage.draw();
    assert_eq!(glyph(&stage, row_of(&stage, "queued"), "queued"), "▸");

    // The to-do header folds the drawer.
    let drawer = row_of(&stage, "active");
    click_glyph(&mut stage, drawer, "▾");
    stage.draw();
    let drawer = row_of(&stage, "active");
    assert_eq!(glyph(&stage, drawer, "active"), turned(90.0));
    let parked = placed(&stage);
    stage.now += Duration::from_millis(50);
    stage.draw();
    let drawer = row_of(&stage, "active");
    assert_eq!(glyph(&stage, drawer, "active"), turned(26.0));
    assert_ne!(placed(&stage), parked, "the to-dos move");
    stage.now += Duration::from_millis(150);
    stage.draw();
    assert_eq!(glyph(&stage, row_of(&stage, "active"), "active"), "▸");

    let plan = row_of(&stage, "Fix the footer links");
    click_glyph(&mut stage, plan, "●");
    stage.now += Duration::from_millis(50);
    stage.draw();
    assert!(
        stage
            .shell
            .shown_row(plan)
            .iter()
            .any(|cell| cell.symbol() == "●"),
        "a plan stays a dot"
    );
}
