//! SWARM's graph drawn: the machines with their slots and the wires
//! between them, on the grid in a terminal and on the desktop alike,
//! under the strip that shows both views.

use super::*;
use crate::app::swarm::graph::tests::app::placed_app;
use crate::app::swarm::tree::tests::entry;
use crate::app::{ChatTab, PaneTab, SwarmView};
use crate::events::{
    ChannelCommand, MergeEntryView, MergeQueueView, MergeStateView, TreeAtView, TreePlaceView,
    UiCommand,
};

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

/// The graph app with `entries` (newest first) in its channel's queue,
/// which has `leaves` leaves and lands on `main` of `o/r`.
fn queue_app(leaves: usize, entries: Vec<MergeEntryView>) -> crate::App {
    let mut app = graph_app();
    let queue = MergeQueueView {
        target: "main".into(),
        web: Some("https://github.com/o/r".into()),
        leaves,
        entries,
        ..MergeQueueView::default()
    };
    let channel_id = "c1".into();
    app.process_command(UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id,
        queue,
    }));
    app
}

/// `entry` at commit `a1b2c3d`, held by `leaf` at `at` when in a tree.
fn pushed(entry: MergeEntryView, place: Option<(usize, TreeAtView)>) -> MergeEntryView {
    MergeEntryView {
        head: "a1b2c3d".into(),
        place: place.map(|(leaf, at)| TreePlaceView {
            leaf: Some(leaf),
            at,
        }),
        ..entry
    }
}

/// A screen tall enough for the machines and the whole pipeline.
fn tall_screen(app: &mut crate::App) -> Vec<String> {
    render_rows_sized(app, 170, 72)
}

/// The first row of `rows` that shows `needle`.
fn row_of(rows: &[String], needle: &str) -> usize {
    let found = rows.iter().position(|row| row.contains(needle));
    found.unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
}

#[test]
fn test_the_graph_draws_each_branch_the_runner_and_the_target_under_the_machines() {
    let landed = MergeEntryView {
        merged: Some("abe1adc0".into()),
        ..entry("q0", "r1", MergeStateView::Merged)
    };
    let entries = vec![
        pushed(entry("q2", "r2", MergeStateView::Queued), None),
        pushed(entry("q1", "r1", MergeStateView::Running), None),
        landed,
    ];
    let rows = tall_screen(&mut queue_app(0, entries));
    let order = [
        "this computer",
        "aura-r1",
        "aura/q1",
        "merge queue",
        "o/r",
        "abe1adc0 · aura/q0",
    ];
    let at: Vec<usize> = order.iter().map(|needle| row_of(&rows, needle)).collect();
    assert!(
        at.windows(2).all(|pair| pair[0] < pair[1]),
        "machines, branches, the runner, the target: {at:?}"
    );
    assert_eq!(
        row_of(&rows, "aura/q1"),
        row_of(&rows, "aura/q2"),
        "one band"
    );
    let screen = rows.join("\n");
    for needle in [
        "q1 a1b2c3d",
        "testing",
        "queued",
        "runner",
        "testing · 1 queued",
        "main",
        "open",
        "2 on the way",
    ] {
        assert!(screen.contains(needle), "no {needle:?} in:\n{screen}");
    }
    assert!(!screen.contains("leaf 1"), "no tree:\n{screen}");
}

#[test]
fn test_a_tree_of_checks_draws_its_leaves_between_the_branches_and_the_root() {
    let entries = vec![
        pushed(
            entry("q3", "r3", MergeStateView::Running),
            Some((1, TreeAtView::Root)),
        ),
        pushed(
            entry("q2", "r2", MergeStateView::Queued),
            Some((1, TreeAtView::Passed)),
        ),
        pushed(
            entry("q1", "r1", MergeStateView::Running),
            Some((0, TreeAtView::Checking)),
        ),
    ];
    let rows = tall_screen(&mut queue_app(2, entries));
    let order = ["aura/q1", "leaf 1 · checking", "root of 2 leaves", "o/r"];
    let at: Vec<usize> = order.iter().map(|needle| row_of(&rows, needle)).collect();
    assert!(
        at.windows(2).all(|pair| pair[0] < pair[1]),
        "branches, leaves, the root, the target: {at:?}"
    );
    assert_eq!(
        row_of(&rows, "leaf 1 · checking"),
        row_of(&rows, "leaf 2 · passed")
    );
    let screen = rows.join("\n");
    for needle in [
        "R3 · at the root",
        "R2 · leaf 2 passed",
        "q3 aura/q3",
        "root",
    ] {
        assert!(screen.contains(needle), "no {needle:?} in:\n{screen}");
    }
    let leaf = &rows[row_of(&rows, "leaf 1 · checking")];
    assert!(
        !leaf.contains("☁ leaf") && !leaf.contains("💻 leaf"),
        "a leaf is no machine: {leaf}"
    );
}
