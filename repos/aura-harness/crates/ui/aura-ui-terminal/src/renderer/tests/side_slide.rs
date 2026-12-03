//! The header's hamburger sliding the right column out and back, on a
//! pinned clock, in every section that has one, and flipping the shared
//! state where there is none.

use super::channels::channel_info_app;
use super::workflows_panel::{views, workflows_app};
use super::*;
use crate::app::{AgentsTab, Pane, PaneTab, ShellApp};
use crate::events::{AgentDefinitionSummary, AgentSummary, UiCommand};
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use std::time::{Duration, Instant};

const WIDTH: u16 = 160;

const fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// The screen drawn at `at`.
fn frame_at(app: &mut crate::App, at: Instant) -> Vec<String> {
    app.set_frame_time(Some(at));
    render_rows(app, WIDTH)
}

/// A left press on the header's hamburger as last drawn.
fn press_toggle(app: &mut crate::App) {
    let cell = app.side_toggle_area().expect("the hamburger is drawn");
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: cell.x + 1,
        row: cell.y,
        modifiers: KeyModifiers::empty(),
    });
}

/// Where the panels were drawn in the last frame: the left column, the
/// main panel and the right column, its Record and side panels as one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Drawn {
    swarm: Option<Rect>,
    chat: Rect,
    right: Option<Rect>,
}

fn drawn(app: &crate::App) -> Drawn {
    let right = match (app.areas.records, app.areas.sandbox) {
        (Some(records), Some(side)) => Some(records.union(side)),
        (records, side) => records.or(side),
    };
    Drawn {
        swarm: app.areas.swarm,
        chat: app.areas.chat.expect("the main panel"),
        right,
    }
}

fn agent(id: &str, definition: Option<&str>) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: id.to_string(),
        definition: definition.map(str::to_string),
        ..AgentSummary::default()
    }
}

/// AGENTS showing an instance of the permanent agent `explorer`.
fn agents_app() -> crate::App {
    let mut app = app_with_model(None);
    app.process_command(UiCommand::SetAgents(vec![agent("x0", Some("explorer"))]));
    app.process_command(UiCommand::SetAgentDefinitions(vec![
        AgentDefinitionSummary {
            name: "explorer".to_string(),
            ..AgentDefinitionSummary::default()
        },
    ]));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Roster));
    app.process_command(UiCommand::SetActiveAgent("x0".to_string()));
    app
}

/// ARCHIVE with the archived agent `dd` opened.
fn archive_app() -> crate::App {
    let mut app = app_with_model(None);
    app.process_command(UiCommand::SetArchivedAgents(vec![agent("dd", None)]));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Archive));
    app.process_command(UiCommand::SetActiveAgent("dd".to_string()));
    app
}

/// WORKFLOWS with `nightly` open, its runs in the right column.
fn workflow_app() -> crate::App {
    let mut app = workflows_app(views());
    app.open_workflow_graph(crate::app::workflow::WorkflowGraph {
        id: "wf-1".to_string(),
        name: "nightly".to_string(),
        graph: crate::canvas::Graph::new(crate::canvas::Trigger::Schedule {
            cron: "0 9 * * *".to_string(),
        }),
        runs: Vec::new(),
    });
    assert!(app.open_workflow_state().is_some());
    app
}

/// Every section with a right column, by name.
fn sections() -> Vec<(&'static str, crate::App)> {
    vec![
        ("PROJECTS", app_with_model(None)),
        ("CHANNELS", channel_info_app(None)),
        ("AGENTS", agents_app()),
        ("ARCHIVE", archive_app()),
        ("WORKFLOWS", workflow_app()),
    ]
}

/// The middle cell of `rect`'s top content row.
const fn inside(rect: Rect) -> (u16, u16) {
    (rect.x + rect.width / 2, rect.y + 1)
}

/// One slide of `app`'s column from `open` (as drawn at `t0`) to its
/// other end: its start, a frame in the middle and its end.
fn slide(name: &str, app: &mut crate::App, t0: Instant, open: Drawn) {
    press_toggle(app);
    frame_at(app, t0);
    assert_eq!(
        drawn(app),
        open,
        "{name}: the first frame starts where it was"
    );
    assert!(
        app.take_redraw(),
        "{name}: the slide asks for the next frame"
    );

    frame_at(app, t0 + ms(50));
    let middle = drawn(app);
    let right = middle.right.expect("part way open");
    let was = open.right.expect("open");
    assert_eq!(middle.swarm, open.swarm, "{name}: the left column stays");
    assert!(right.width < was.width, "{name}: {right:?} {was:?}");
    assert_eq!(right.right(), was.right(), "{name}: it keeps to the edge");
    assert!(middle.chat.right() > open.chat.right(), "{name}: it grows");
    assert!(middle.chat.right() < right.x, "{name}: up to the column");
    // A press lands on what is drawn under it.
    let (x, y) = inside(right);
    assert!(
        matches!(app.panel_at(x, y), Some(Pane::Records | Pane::Side)),
        "{name}: the column"
    );
    assert_eq!(
        app.panel_at(open.chat.right() + 1, middle.chat.y + 1),
        Some(Pane::Chat),
        "{name}: where the main panel grew"
    );
    assert!(app.take_redraw(), "{name}: still sliding");
    assert!(app.side_sliding());

    frame_at(app, t0 + ms(150));
    let closed = drawn(app);
    assert_eq!(closed.right, None, "{name}: closed");
    assert_eq!(closed.swarm, open.swarm, "{name}: the left column stays");
    assert!(
        closed.chat.right() >= was.right() - 1,
        "{name}: to the edge"
    );
    let (x, y) = inside(was);
    assert_eq!(app.panel_at(x, y), Some(Pane::Chat), "{name}: after");
    assert!(!app.side_sliding(), "{name}: at rest");
    assert!(!app.take_redraw(), "{name}: no frames after its end");
    frame_at(app, t0 + ms(200));
    assert_eq!(drawn(app), closed, "{name}: nothing moves after");
}

/// `slide`'s way back: from closed to exactly where the column was.
fn slide_back(name: &str, app: &mut crate::App, t1: Instant, open: Drawn) {
    let closed = drawn(app);
    press_toggle(app);
    frame_at(app, t1);
    assert_eq!(drawn(app), closed, "{name}: starts closed");
    frame_at(app, t1 + ms(50));
    let middle = drawn(app);
    let right = middle.right.expect("part way open");
    assert!(right.width < open.right.expect("open").width, "{name}");
    assert!(middle.chat.right() > open.chat.right(), "{name}");
    let (x, y) = inside(right);
    assert!(matches!(
        app.panel_at(x, y),
        Some(Pane::Records | Pane::Side)
    ));
    assert!(app.take_redraw(), "{name}: still sliding");
    frame_at(app, t1 + ms(150));
    assert_eq!(drawn(app), open, "{name}: back on exactly its rects");
    assert!(!app.take_redraw(), "{name}: at rest");
}

#[test]
fn the_hamburger_slides_the_right_column_out_and_back_in_every_section() {
    for (name, mut app) in sections() {
        let t0 = Instant::now();
        let screen = frame_at(&mut app, t0).join("\n");
        let open = drawn(&app);
        assert!(open.right.is_some(), "{name} has a right column:\n{screen}");
        let _ = app.take_redraw();

        slide(name, &mut app, t0 + ms(10), open);
        assert!(!app.side_column_open(), "{name}");
        slide_back(name, &mut app, t0 + ms(400), open);
        assert!(app.side_column_open(), "{name}");
    }
}

#[test]
fn a_press_during_the_slide_turns_it_back_from_where_it_is() {
    let mut app = app_with_model(None);
    let t0 = Instant::now();
    frame_at(&mut app, t0);
    let open = drawn(&app);
    press_toggle(&mut app);
    frame_at(&mut app, t0);
    frame_at(&mut app, t0 + ms(40));
    let middle = drawn(&app);
    press_toggle(&mut app);
    frame_at(&mut app, t0 + ms(41));
    assert_eq!(drawn(&app), middle, "no jump");
    frame_at(&mut app, t0 + ms(41) + ms(150));
    assert_eq!(drawn(&app), open);
}

/// A move from one place on screen to another.
type Go = fn(&mut crate::App);

/// Places with no right column, each reached from PROJECTS, and the way
/// back there.
fn bare_places() -> Vec<(&'static str, Go, Go)> {
    fn home(app: &mut crate::App) {
        app.switch_shell_app(ShellApp::Home);
    }
    fn projects(app: &mut crate::App) {
        app.select_pane_tab(PaneTab::Agents(AgentsTab::Projects));
    }
    vec![
        (
            "PROFILE",
            |app| app.switch_shell_app(ShellApp::Profile),
            home,
        ),
        (
            "SETTINGS",
            |app| app.switch_shell_app(ShellApp::Settings),
            home,
        ),
        (
            "INTEGRATIONS",
            |app| app.select_pane_tab(PaneTab::Agents(AgentsTab::Integrations)),
            projects,
        ),
        (
            "CHANNELS",
            |app| app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels)),
            projects,
        ),
        (
            "BENCH",
            |app| app.select_pane_tab(PaneTab::Agents(AgentsTab::Bench)),
            projects,
        ),
    ]
}

#[test]
fn without_a_right_column_the_hamburger_flips_the_shared_state() {
    for (name, go, back) in bare_places() {
        let mut app = app_with_model(None);
        let t0 = Instant::now();
        frame_at(&mut app, t0);
        go(&mut app);
        frame_at(&mut app, t0);
        let before = drawn(&app);
        assert_eq!(before.right, None, "{name} has no right column");

        press_toggle(&mut app);
        assert!(!app.side_column_open(), "{name}: flipped");
        assert!(!app.side_sliding(), "{name}: nothing to slide");
        frame_at(&mut app, t0 + ms(16));
        assert_eq!(drawn(&app), before, "{name}: the layout stays");

        back(&mut app);
        frame_at(&mut app, t0 + ms(32));
        assert_eq!(drawn(&app).right, None, "{name}: closed back there");
        go(&mut app);
        frame_at(&mut app, t0 + ms(48));
        press_toggle(&mut app);
        back(&mut app);
        frame_at(&mut app, t0 + ms(64));
        assert!(drawn(&app).right.is_some(), "{name}: open back there");
    }
}

#[test]
fn without_a_right_column_the_hamburger_leaves_an_expanded_chat() {
    let mut app = app_with_model(None);
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Integrations));
    app.toggle_chat_expanded();
    render_rows(&mut app, WIDTH);
    press_toggle(&mut app);
    assert!(app.chat_expanded(), "still expanded");
    assert!(!app.side_column_open());
}

#[test]
fn hiding_the_column_in_a_channel_hides_it_in_projects() {
    let mut app = channel_info_app(None);
    render_rows(&mut app, WIDTH);
    press_toggle(&mut app);
    app.settle_side_slide();
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Projects));
    render_rows(&mut app, WIDTH);
    assert_eq!(drawn(&app).right, None);
    assert!(!app.side_column_shown());
}

#[test]
fn panel_commands_open_a_closed_column_at_once_with_their_panel() {
    for (command, records, side) in [
        ("/record", true, false),
        ("/files", false, true),
        ("/inbox", true, false),
    ] {
        let mut app = app_with_model(None);
        render_rows(&mut app, WIDTH);
        press_toggle(&mut app);
        app.settle_side_slide();
        submit(&mut app, command);
        assert!(app.side_column_open(), "{command}");
        assert!(!app.side_sliding(), "{command}: no slide");
        assert_eq!(
            (app.record_panel_visible(), app.sandbox_panel_visible()),
            (records, side),
            "{command}"
        );
    }
}

#[test]
fn every_width_the_column_slides_through_draws() {
    for (name, mut app) in sections() {
        let t0 = Instant::now();
        frame_at(&mut app, t0);
        let full = drawn(&app).right.expect("open").width;
        let steps = u32::from(full) * 4;
        let mut widths = std::collections::BTreeSet::new();
        for step in 0..=steps {
            #[allow(clippy::cast_precision_loss)]
            let openness = step as f32 / steps as f32;
            app.hold_side_column(openness);
            frame_at(&mut app, t0);
            if let Some(right) = drawn(&app).right {
                widths.insert(right.width);
            }
        }
        let every: std::collections::BTreeSet<u16> = (3..=full).collect();
        assert_eq!(widths, every, "{name}");
    }
}
