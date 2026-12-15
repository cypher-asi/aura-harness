use super::support::{cell_point, click_glyph, row_of};
use super::*;
use aura_ui::icon::Icon;

/// An agent row's fold chevron, open and folded: the design system's fold
/// icons, which the desktop draws as Carbon's chevron.
const OPEN: &str = Icon::FoldOpen.hosted();
const FOLDED: &str = Icon::FoldClosed.hosted();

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
    let col = on_row.iter().position(|cell| cell.symbol() == OPEN);
    let col = u16::try_from(col.expect("a0 is open over the agent it spawned")).unwrap();
    let shown = |stage: &Stage| {
        let row = stage.shell.shown_row(row);
        row[usize::from(col)].symbol().to_string()
    };

    stage.shell.pointer_moved(cell_point(&stage, col, row));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let turned = |degrees: f32| {
        crate::shapes::chevron_in(crate::shapes::ChevronFace::Carbon, degrees).to_string()
    };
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
    assert_eq!(shown(&stage), FOLDED, "folded");
    assert!(!stage.shell.dirty(), "and the frames stop");
}

#[test]
fn a_click_that_folds_an_agent_closes_its_list_as_the_chevron_turns() {
    let mut stage = stage();
    let (parent, child) = parent_over_child(&mut stage);
    let open = marks(&stage, child);
    assert!(!open.is_empty(), "the child is on screen");

    click_glyph(&mut stage, parent, OPEN);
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

    click_glyph(&mut stage, parent, FOLDED);
    stage.draw();
    let child = row_of(&stage, "Agent a1");
    let opening = marks(&stage, child);
    stage.now += Duration::from_millis(150);
    stage.draw();
    assert_ne!(marks(&stage, child), opening, "the child grows into place");
    assert!(stage.shell.text().contains("Agent a1"));
    assert!(!stage.shell.dirty(), "and the frames stop");
}

#[test]
fn an_agent_over_a_busy_spawn_folds_under_its_spinner_as_under_a_chevron() {
    let mut stage = stage();
    let (parent, child) = parent_over(&mut stage, true);
    let open = marks(&stage, child);
    let col = stage
        .shell
        .shown_row(parent)
        .iter()
        .position(|cell| cell.symbol() == OPEN);
    let col = u16::try_from(col.expect("a0 is open over a1")).unwrap();

    click_glyph(&mut stage, parent, OPEN);
    stage.draw();
    let marker = stage.shell.shown_row(parent)[usize::from(col)]
        .symbol()
        .to_string();
    assert!(
        crate::shell::pointer::fold::spinner(&marker),
        "folded over a busy agent, the marker is its spinner: {marker:?}"
    );
    assert_eq!(
        marks(&stage, child),
        open,
        "as the click lands, a1 is in place"
    );
    stage.now += Duration::from_millis(50);
    stage.draw();
    assert_ne!(marks(&stage, child), open, "a1 is closing");
    stage.now += Duration::from_millis(150);
    stage.draw();
    assert!(!stage.shell.text().contains("Agent a1"), "folded");
    assert!(!stage.shell.dirty(), "and the frames stop");

    stage.shell.pointer_moved(cell_point(&stage, col, parent));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let child = row_of(&stage, "Agent a1");
    let opening = marks(&stage, child);
    stage.now += Duration::from_millis(150);
    stage.draw();
    assert_ne!(
        marks(&stage, child),
        opening,
        "a click on the spinner grows a1 back"
    );
    assert!(!stage.shell.dirty(), "and the frames stop");
}

/// `a0` open over `a1`: the parent's row and the child's.
fn parent_over_child(stage: &mut Stage) -> (u16, u16) {
    parent_over(stage, false)
}

/// `a0` open over `a1`, which is at work when `busy`: the parent's row and
/// the child's.
fn parent_over(stage: &mut Stage, busy: bool) -> (u16, u16) {
    use aura_ui::events::AgentSummary;

    let agents = [("a0", 0, false), ("a1", 1, busy)]
        .map(|(id, depth, running)| AgentSummary {
            id: id.to_string(),
            name: format!("Agent {id}"),
            zns_id: format!("0://terminal/{id}"),
            depth,
            running,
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

/// Quads whose center sits on grid row `y`, as `(y, h)`, ignoring a
/// scrollbar or a border that runs the whole panel, and the spinners,
/// whose quads change from frame to frame.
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
        .filter(|quad| !matches!(quad.motion, crate::scene::Motion::Glyph { .. }))
        .map(|quad| (quad.y, quad.h))
        .collect();
    found.sort_unstable();
    found
}

/// The painted top and bottom of grid row `y`, as the painter places it
/// in a band drawn taller than the grid.
#[allow(clippy::cast_possible_truncation)]
fn row_span(shell: &crate::shell::Shell, grid: i32, cell: i32, y: u16) -> (i32, i32) {
    let plain = grid + i32::from(y) * cell;
    let Some(band) = shell.tabs.front().tui.list_bands().iter().find(|band| {
        band.rows.contains(&y) && (f32::from(band.tall) - shell.metrics.cell.height).abs() >= 0.5
    }) else {
        return (plain, plain + cell);
    };
    let k = y - band.rows.start;
    let (top, next) = painted_span(shell, band, k);
    let band_top = plain - (f32::from(k) * shell.metrics.cell.height).round() as i32;
    (
        band_top + top.round() as i32,
        band_top + next.round() as i32,
    )
}

/// Where `band`'s row `k` is painted, its top and the next row's, in
/// pixels below the top of the band's first grid row.
fn painted_span(
    shell: &crate::shell::Shell,
    band: &aura_ui_terminal::ListBand,
    k: u16,
) -> (f32, f32) {
    let grid = (shell.cells.as_slice(), usize::from(shell.cols));
    crate::paint::band_row_span(band, shell.metrics, grid, k)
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
