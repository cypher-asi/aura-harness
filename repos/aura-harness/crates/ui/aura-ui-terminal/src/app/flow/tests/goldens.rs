//! Whole screens of the GRAPH and TIME tabs, recorded before batch 6 of
//! the zui migration (`repos/zui/docs/migration.md`) moved their drawing.

use super::*;
use crate::Theme;

/// The screen `app` draws, as a golden of the side views.
fn check(app: &mut App, name: &str) {
    // On a held clock: the goldens show the FILES tab still blank,
    // however long the machine takes to get to each.
    app.hold_frame_time();
    let backend = ratatui::backend::TestBackend::new(140, 40);
    let mut terminal = ratatui::Terminal::new(backend).expect("a test terminal");
    terminal
        .draw(|frame| crate::render(frame, app, &Theme::cyber()))
        .expect("drawn");
    crate::golden_tests::check_in("side_views", name, terminal.backend().buffer());
}

#[test]
fn the_graph_at_each_zoom() {
    let mut app = app_with_flow();
    check(&mut app, "graph_full");
    press(&mut app, KeyCode::Char('-'));
    check(&mut app, "graph_compact");
    press(&mut app, KeyCode::Char('-'));
    press(&mut app, KeyCode::Char('-'));
    check(&mut app, "graph_map");
}

#[test]
fn a_folded_lead_and_a_benchmarks_timeline() {
    check(&mut lead_folded(), "graph_folded");
    check(&mut benchmark_on_time(), "time_benchmark");
    let (lanes, nodes) = delegation();
    check(&mut time_with(lanes, nodes), "time_delegation");
}

#[test]
fn a_hosted_canvas_leaves_its_cells_to_the_front_end() {
    check(&mut hosted_app(), "graph_hosted");
}
