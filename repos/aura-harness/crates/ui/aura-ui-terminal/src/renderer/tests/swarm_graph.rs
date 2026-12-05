//! SWARM's graph drawn: the machines with their slots and the wires
//! between them, on the grid in a terminal and on the desktop alike,
//! under the strip that shows both views.

use super::*;
use crate::app::swarm::graph::tests::app::placed_app;
use crate::app::{ChatTab, PaneTab, SwarmView};

fn graph_app() -> crate::App {
    let mut app = placed_app();
    app.set_swarm_view(SwarmView::Graph);
    app
}

fn screen(app: &mut crate::App) -> String {
    render_rows_sized(app, 160, 48).join("\n")
}

#[test]
fn test_the_graph_shows_each_machine_its_slots_and_the_wires_between() {
    let mut app = graph_app();
    let screen = screen(&mut app);
    for needle in [
        "this computer",
        "aura-r1",
        "aura-r3",
        "CO",
        "R1",
        "S1",
        "working",
        "held",
        "╭─",
        "▼",
        "┬",
    ] {
        assert!(screen.contains(needle), "no {needle:?} in:\n{screen}");
    }
    assert!(
        screen.contains("← LE"),
        "r1 is run from this computer:\n{screen}"
    );
}

#[test]
fn test_the_strip_shows_both_views_in_either() {
    for view in SwarmView::ALL {
        let mut app = placed_app();
        app.set_swarm_view(view);
        let screen = screen(&mut app);
        assert!(
            screen.contains(" List ") && screen.contains(" Graph "),
            "{view:?}:\n{screen}"
        );
    }
}

#[test]
fn test_a_desktop_gets_only_the_strip_as_a_pane_view_and_no_canvas() {
    let mut app = graph_app();
    app.set_host_panels(true);
    render_rows_sized(&mut app, 160, 48);
    let tab = PaneTab::Chat(ChatTab::Swarm);
    let views: Vec<_> = app.pane_views().iter().filter(|v| v.tab == tab).collect();
    assert_eq!(views.len(), 1, "the strip");
    assert_eq!(views[0].rows.height, 1);
    assert_eq!(app.hosted_canvas(), None, "drawn on the grid");
}
