//! PROJECTS paints from its view exactly as from the grid: the tree, the
//! projects stacked with no blank row between them, the small "+" button
//! lit under the pointer and the archive button that shows while the
//! pointer is on an agent.

use super::fixtures::{agent, seed};
use super::panels::{band_of, list_of, on_row, same_both_ways, view_of};
use crate::geom::Point;
use crate::shell::tests::{stage, Stage};
use crate::tab_bar;
use aura_ui::events::{AgentSummary, UiCommand};
use aura_ui_terminal::view::{ListRow, RowEnd};
use aura_ui_terminal::{AgentsTab, PaneTab};

const PROJECTS: PaneTab = PaneTab::Agents(AgentsTab::Projects);

fn now_ms() -> u64 {
    u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or_default()
}

fn open(h: &mut Stage) {
    h.shell.tabs.front_mut().tui.select_pane_tab(PROJECTS);
    h.shell.frame(h.now);
}

fn hover(h: &mut Stage, k: u16) {
    h.shell.pointer_moved(on_row(h, PROJECTS, k));
    h.shell.frame(h.now);
}

/// The "+" at the right of project row `k`.
fn on_add(h: &Stage, k: u16) -> Point {
    let view = view_of(h, PROJECTS);
    let cell = h.shell.metrics.cell;
    let origin = h.shell.metrics.origin(h.shell.grid_area(), h.shell.cols);
    let top = origin.y + tab_bar::height(&h.shell.metrics) + f32::from(view.rows.y) * cell.height;
    let band = band_of(h.shell.tabs.front().tui.list_bands(), &view);
    let band = band.expect("the list is drawn taller");
    // Under the search row, a single-line row tall.
    let head = f32::from(band.single);
    Point::new(
        origin.x + (f32::from(view.rows.x + view.rows.width) - 1.5) * cell.width,
        top + head + (f32::from(k) + 0.5) * f32::from(band.tall),
    )
}

fn lead(id: &str, name: &str, project: &str) -> AgentSummary {
    AgentSummary {
        last_active_ms: Some(now_ms() - 60_000),
        ..agent(id, name, 0, Some(project))
    }
}

fn projects(h: &mut Stage) {
    let mut failed = agent("a2", "Reviewer", 1, None);
    failed.error = Some("the checks failed".into());
    h.apply([UiCommand::SetAgents(vec![
        lead("a1", "Agent01", "aura-harness"),
        failed,
        lead("a3", "Lead", "website"),
    ])]);
    open(h);
}

/// Index of the row whose item is named `name`.
fn row_named(rows: &[ListRow], name: &str) -> Option<usize> {
    rows.iter()
        .position(|row| row.item().is_some_and(|item| item.name == name))
}

#[test]
fn projects_paint_from_their_view_with_the_button_under_the_pointer() {
    let mut h = stage();
    seed(&mut h);
    projects(&mut h);
    let list = list_of(&h, PROJECTS);
    assert!(
        !list.rows.iter().any(|row| matches!(row, ListRow::Blank)),
        "no blank row between the projects"
    );
    let reviewer = row_named(&list.rows, "Reviewer").expect("Reviewer");
    assert_eq!(
        row_named(&list.rows, "WEBSITE"),
        Some(reviewer + 1),
        "the next project's header comes right after the last agent"
    );
    let agent = row_named(&list.rows, "Agent01").expect("Agent01");
    same_both_ways("projects", &mut h);

    hover(&mut h, u16::try_from(agent).unwrap_or(u16::MAX));
    let list = list_of(&h, PROJECTS);
    let shown = list
        .rows
        .iter()
        .find_map(|row| row.item().filter(|item| item.name == "Agent01"))
        .expect("Agent01");
    assert!(
        !shown.buttons.is_empty(),
        "the archive button is on the row"
    );
    same_both_ways("projects-hovered", &mut h);

    h.shell.pointer_moved(on_add(&h, 0));
    h.shell.frame(h.now);
    let list = list_of(&h, PROJECTS);
    let project = list
        .rows
        .first()
        .and_then(ListRow::item)
        .expect("the project");
    assert!(
        matches!(&project.end, Some(RowEnd::Button(button)) if button.hovered),
        "the + button is lit"
    );
    same_both_ways("projects-add", &mut h);
}

#[test]
fn a_failed_agent_shows_the_red_dot_on_projects() {
    use aura_ui_terminal::components::{StatusDot, StatusIcon};
    let mut h = stage();
    seed(&mut h);
    // Idle once it failed: a busy agent's spinner stands in for its dot.
    let mut failed = agent("a2", "Reviewer", 1, None);
    failed.error = Some("the checks failed".into());
    failed.running = false;
    h.apply([UiCommand::SetAgents(vec![
        lead("a1", "Agent01", "aura-harness"),
        failed,
    ])]);
    open(&mut h);
    let list = list_of(&h, PROJECTS);
    let reviewer = list
        .rows
        .iter()
        .find_map(|row| row.item().filter(|item| item.name == "Reviewer"))
        .expect("Reviewer");
    let dot = StatusDot::Failed;
    assert_eq!(
        reviewer.icon,
        StatusIcon::new(dot.glyph(), dot.color(&h.shell.tui_theme)),
        "the agent dot in the failure red, no `!`"
    );
    same_both_ways("projects-failed-dot", &mut h);
}
