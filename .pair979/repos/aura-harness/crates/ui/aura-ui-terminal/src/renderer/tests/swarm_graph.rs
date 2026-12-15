//! SWARM's graph drawn: the machines with their slots and the wires
//! between them, on the grid in a terminal and on the desktop alike,
//! under the strip that shows both views.

use super::*;
use crate::app::swarm::graph::tests::app::placed_app;
use crate::app::swarm::tree::tests::entry;
use crate::app::{ChatTab, PaneTab, SwarmView};
use crate::design::{ICON_COLUMNS, ICON_GAP};
use crate::events::{
    ChannelCommand, MergeEntryView, MergeQueueView, MergeStateView, TreeAtView, TreePlaceView,
    UiCommand,
};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;

/// The placed app on the graph, the chat panel over the others so the
/// graph has the screen's width.
fn graph_app() -> crate::App {
    let mut app = placed_app();
    app.set_swarm_view(SwarmView::Graph);
    app.expand_pane(crate::app::Pane::Chat);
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
    let rows = render_rows_sized(app, 170, 120);
    assert_eq!(graph_ellipses(app, 170, 120), 0, "nothing cut short");
    rows
}

/// The cells `app` draws on a screen `width` × `height`, and where its
/// graph was drawn.
fn drawn(app: &mut crate::App, width: u16, height: u16) -> (Buffer, ratatui::layout::Rect) {
    let mut terminal = ratatui::Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, &test_theme()))
        .unwrap();
    let area = app.swarm_graph().area().expect("the graph is drawn");
    (terminal.backend().buffer().clone(), area)
}

/// How many cells of the graph show `…`.
fn graph_ellipses(app: &mut crate::App, width: u16, height: u16) -> usize {
    let (buffer, area) = drawn(app, width, height);
    (area.top()..area.bottom())
        .flat_map(|y| (area.left()..area.right()).map(move |x| (x, y)))
        .filter(|&at| buffer[at].symbol() == "…")
        .count()
}

/// The screen cell `text`, one column a character, starts at in `area`.
fn find(buffer: &Buffer, area: ratatui::layout::Rect, text: &str) -> (u16, u16) {
    let chars: Vec<char> = text.chars().collect();
    let width = u16::try_from(chars.len()).unwrap();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right().saturating_sub(width) {
            let here =
                (chars.iter().zip(x..)).all(|(c, x)| buffer[(x, y)].symbol() == c.to_string());
            if here {
                return (x, y);
            }
        }
    }
    panic!("no {text:?} in the graph");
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
        "q1  a1b2c3d",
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
        "q3  aura/q3",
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

#[test]
fn test_every_node_shows_its_words_whole_one_fact_a_line() {
    let mut app = graph_app();
    assert_eq!(graph_ellipses(&mut app, 160, 48), 0, "nothing cut short");
    let (buffer, area) = drawn(&mut app, 160, 48);
    let (x, y) = find(&buffer, area, "R3  rust-engineer");
    let below = |row: u16, text: &str| {
        let found = (0..u16::try_from(text.chars().count()).unwrap())
            .map(|dx| buffer[(x + dx, y + row)].symbol().to_owned())
            .collect::<String>();
        assert_eq!(found, text, "row {row} under R3");
    };
    below(1, "held");
    below(2, "← CO · Waiting for");
}

#[test]
fn test_icons_keep_the_list_rows_room_before_the_words() {
    let mut app = graph_app();
    app.set_host_icons(true);
    let (buffer, area) = drawn(&mut app, 160, 48);
    let room = u16::try_from(ICON_COLUMNS + ICON_GAP).unwrap();
    // The title's mark, then the icon column's blank and the gap.
    let (name, y) = find(&buffer, area, "this computer");
    let mark = crate::icon::Icon::Laptop.glyph(true).trim_end();
    assert_eq!(buffer[(name - room, y)].symbol(), mark);
    for x in name - room + 1..name {
        assert_eq!(buffer[(x, y)].symbol(), " ", "column {x}");
    }
    // A slot's dot, centred across the icon column, its code after it.
    let (code, y) = find(&buffer, area, "CO  coordinator");
    let dot = &buffer[(code - room, y)];
    assert_ne!(dot.symbol(), " ", "the dot");
    let (dot_x, dot_y) = (code - room, y);
    let centred = (app.content_runs().iter())
        .any(|run| run.kind == crate::RunKind::CentredIcon && run.contains(dot_x, dot_y));
    assert!(centred, "centred by the front end");
    for x in code - room + 1..code {
        assert_eq!(buffer[(x, y)].symbol(), " ", "column {x}");
    }
}
