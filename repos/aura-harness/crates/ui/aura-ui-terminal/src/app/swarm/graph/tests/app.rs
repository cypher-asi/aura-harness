//! The graph in the app: the strip switches to it and back, the choice
//! is kept with the selection, the wheel pans it, its slots open chats,
//! and it follows the channel as it changes.

use crate::app::swarm::graph::model::SlotFill;
use crate::app::swarm::tests::{channel_app, draw};
use crate::app::swarm::tree::tests::channel;
use crate::app::{App, ChatTab, LastSelection, SwarmView};
use crate::events::UiCommand;
use crate::host::{PlacementState, PlacementView};
use crossterm::event::{KeyModifiers, MouseEventKind};
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use ratatui::Terminal;

/// `id` placed on the machine of `root`, named `aura-<root>`.
pub(crate) fn place(app: &mut App, id: &str, root: &str) {
    app.process_command(UiCommand::SetPlacement {
        agent_id: id.into(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            machine: Some(format!("aura-{root}")),
            machine_state: Some("ready".into()),
            runs_on: (id != root).then(|| root.to_owned()),
            ..PlacementState::default()
        },
    });
}

/// The channel app on SWARM, with `r1` and its subagent, `r2` and `r3`
/// on machines of their own.
pub(crate) fn placed_app() -> App {
    let mut app = channel_app();
    place(&mut app, "r1", "r1");
    place(&mut app, "s1", "r1");
    place(&mut app, "r2", "r2");
    place(&mut app, "r3", "r3");
    app.show_chat_tab(ChatTab::Swarm);
    app
}

fn draw_sized(app: &mut App, (width, height): (u16, u16)) {
    let theme = crate::Theme::cyber();
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &theme))
        .unwrap();
}

/// Where the strip drew `view`'s chip.
fn chip(app: &App, view: SwarmView) -> Rect {
    (app.swarm.strip.iter())
        .find(|(_, at)| *at == view)
        .map(|(area, _)| *area)
        .expect("the chip is drawn")
}

/// Where the slot of node `id` was drawn.
fn slot_of(app: &App, id: &str) -> Rect {
    let node = app.swarm.tree.nodes.iter().position(|n| n.id == id);
    let graph = &app.swarm.graph;
    (graph.drawn.iter())
        .find(|(_, at)| graph.fill_of(*at) == node.map(SlotFill::Node).as_ref())
        .map(|(area, _)| *area)
        .expect("the slot is drawn")
}

#[test]
fn the_strip_switches_to_the_graph_and_back() {
    let mut app = placed_app();
    draw(&mut app);
    assert_eq!(app.swarm_view(), SwarmView::List, "the list first");
    let graph = chip(&app, SwarmView::Graph);
    assert!(app.click_swarm(graph.x + 1, graph.y));
    assert_eq!(app.swarm_view(), SwarmView::Graph);
    draw(&mut app);
    assert!(app.swarm.drawn.is_empty(), "no list rows");
    assert!(!app.swarm.graph.drawn.is_empty(), "slots");
    let list = chip(&app, SwarmView::List);
    assert!(app.click_swarm(list.x + 1, list.y));
    assert_eq!(app.swarm_view(), SwarmView::List);
}

#[test]
fn the_view_is_kept_with_the_selection() {
    let mut app = placed_app();
    app.set_swarm_view(SwarmView::Graph);
    let saved = app.last_selection();
    assert_eq!(saved.swarm_view, SwarmView::Graph);
    let mut next = App::new();
    next.restore_selection(saved);
    assert_eq!(next.swarm_view(), SwarmView::Graph);
    assert_eq!(
        next.last_selection().swarm_view,
        SwarmView::Graph,
        "before it is brought back"
    );
    assert_eq!(LastSelection::parse("{}").swarm_view, SwarmView::List);
}

#[test]
fn the_wheel_pans_the_graph_and_stops_at_its_edges() {
    let mut app = placed_app();
    app.set_swarm_view(SwarmView::Graph);
    draw_sized(&mut app, (90, 18));
    let graph = &app.swarm.graph;
    let area = graph.viewport.view().expect("drawn").area;
    let (width, height) = graph.layout().size;
    let most = (
        width.saturating_sub(area.width),
        height.saturating_sub(area.height),
    );
    assert!(
        most.1 > 0,
        "taller than the panel: {height} in {}",
        area.height
    );
    for _ in 0..50 {
        app.wheel_swarm(MouseEventKind::ScrollDown, KeyModifiers::NONE);
        app.wheel_swarm(MouseEventKind::ScrollDown, KeyModifiers::SHIFT);
    }
    let pan = app.swarm.graph.viewport.pan();
    assert_eq!(
        pan,
        (f32::from(most.0), f32::from(most.1)),
        "at the far edges"
    );
    app.scroll_up(1000);
    app.wheel_swarm(MouseEventKind::ScrollLeft, KeyModifiers::NONE);
    for _ in 0..50 {
        app.wheel_swarm(MouseEventKind::ScrollUp, KeyModifiers::SHIFT);
    }
    assert_eq!(
        app.swarm.graph.viewport.pan(),
        (0.0, 0.0),
        "back at the top left"
    );
}

#[test]
fn a_drag_on_the_canvas_pans_it() {
    let mut app = placed_app();
    app.set_swarm_view(SwarmView::Graph);
    draw_sized(&mut app, (90, 18));
    let area = app.swarm.graph.viewport.view().expect("drawn").area;
    let (x, y) = (area.x..area.right())
        .rev()
        .flat_map(|x| (area.y + 6..area.bottom()).rev().map(move |y| (x, y)))
        .find(|&(x, y)| app.swarm_slot_at(x, y).is_none())
        .expect("a cell off every slot");
    assert!(app.click_swarm(x, y), "the canvas takes the press");
    assert!(app.drag_swarm(x, y - 3));
    assert!(app.swarm.graph.viewport.pan().1 > 0.0);
    assert!(app.release_swarm());
    assert!(!app.drag_swarm(x, y - 6), "the drag ended");
}

#[test]
fn a_click_on_a_members_slot_opens_its_chat() {
    let mut app = placed_app();
    let (tx, _rx) = tokio::sync::mpsc::channel(64);
    app.link.event_tx = Some(tx);
    app.set_swarm_view(SwarmView::Graph);
    draw(&mut app);
    let r1 = slot_of(&app, "r1");
    assert!(app.click_swarm(r1.x + 4, r1.y));
    assert_eq!(app.chat_tab(), ChatTab::Chat, "its chat shows");
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("r1"));
}

#[test]
fn a_member_starting_work_shows_on_its_slot_at_the_next_draw() {
    let mut app = placed_app();
    app.set_swarm_view(SwarmView::Graph);
    draw(&mut app);
    let state = |app: &App| {
        let machine = (app.swarm.graph.graph().machines.iter())
            .find(|m| m.name == "aura-r3")
            .expect("r3's machine");
        machine.slots[0].state
    };
    assert_eq!(state(&app).word(), "held");
    let mut changed = channel();
    changed.members[5].waiting_for_sign_in = false;
    changed.members[5].running = true;
    app.process_command(UiCommand::SetChannels(vec![changed]));
    draw(&mut app);
    assert_eq!(state(&app).word(), "working");
}
