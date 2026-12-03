//! The top bar's hamburger sliding the right column out and back, a
//! frame of the display at a time, and the pointer landing on what each
//! frame draws.

use super::*;
use crate::router::Tabs;
use ratatui::layout::Rect;
use tokio::sync::mpsc;

/// A frame of a 60 Hz display.
const FRAME: Duration = Duration::from_millis(16);

/// Where the front tab drew its main panel and its right column, the
/// Record and side panels as one.
fn layout(stage: &Stage) -> (Rect, Option<Rect>) {
    let tui = &stage.shell.tabs.front().tui;
    let area = |pane: Pane| {
        tui.pane_chrome()
            .iter()
            .find(|chrome| chrome.pane == pane)
            .map(|chrome| chrome.area)
    };
    let right = match (area(Pane::Records), area(Pane::Side)) {
        (Some(records), Some(side)) => Some(records.union(side)),
        (records, side) => records.or(side),
    };
    (area(Pane::Chat).expect("the main panel"), right)
}

/// The pane the terminal UI hears a press at window point `at` on.
fn pane_under(stage: &mut Stage, at: Point) -> Option<Pane> {
    stage.shell.pointer_moved(at);
    let cell = stage.shell.pointer.cell.expect("on the grid");
    stage.shell.tabs.front().tui.panel_at(cell.x, cell.y)
}

/// The window point in the middle of `rect`.
fn middle(stage: &Stage, rect: Rect) -> Point {
    support::cell_point(stage, rect.x + rect.width / 2, rect.y + rect.height / 2)
}

/// Draw a frame every [`FRAME`] while the shell asks for one, and
/// return the layout of each, the last at rest.
fn slide_frames(stage: &mut Stage) -> Vec<(Rect, Option<Rect>)> {
    let mut frames = Vec::new();
    while stage.shell.dirty() {
        assert!(frames.len() < 20, "the slide ends");
        stage.now += FRAME;
        stage.draw();
        frames.push(layout(stage));
    }
    frames
}

#[test]
fn the_hamburger_slides_the_right_column_out_and_the_main_panel_over() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    let (chat, right) = layout(&stage);
    let right = right.expect("the right column");

    stage.click(Hit::SideToggle, MouseButton::Left);
    assert!(stage.shell.dirty(), "the slide asks for frames");
    let frames = slide_frames(&mut stage);
    assert!(frames.len() >= 5, "it moves over frames: {}", frames.len());
    let (closed_chat, closed) = *frames.last().expect("frames");
    assert_eq!(closed, None, "closed at the end");
    assert!(closed_chat.right() >= right.right() - 1, "{closed_chat:?}");
    assert!(!stage.shell.dirty(), "no frames after it rests");
    let widths: Vec<u16> = frames
        .iter()
        .map(|(_, right)| right.map_or(0, |right| right.width))
        .collect();
    assert!(widths.windows(2).all(|w| w[1] <= w[0]), "{widths:?}");
    for (main, column) in &frames {
        assert!(main.right() >= chat.right(), "the main panel only grows");
        if let Some(column) = column {
            assert_eq!(column.right(), right.right(), "it keeps to the edge");
        }
    }

    // Back again, to exactly where it was.
    stage.click(Hit::SideToggle, MouseButton::Left);
    let frames = slide_frames(&mut stage);
    assert_eq!(frames.last().copied(), Some((chat, Some(right))));
    assert!(!stage.shell.dirty());
}

#[test]
fn a_press_during_and_after_the_slide_lands_on_what_is_drawn() {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    let (chat, right) = layout(&stage);
    let right = right.expect("the right column");

    stage.click(Hit::SideToggle, MouseButton::Left);
    stage.now += FRAME * 2;
    stage.draw();
    let (grown, column) = layout(&stage);
    let column = column.expect("part way closed");
    assert!(column.width < right.width && grown.right() > chat.right());
    let at = middle(&stage, column);
    assert!(
        matches!(pane_under(&mut stage, at), Some(Pane::Records | Pane::Side)),
        "the narrowed column"
    );
    let at = support::cell_point(&stage, chat.right() + 1, chat.y + chat.height / 2);
    assert_eq!(pane_under(&mut stage, at), Some(Pane::Chat), "grown into");

    slide_frames(&mut stage);
    let at = middle(&stage, right);
    assert_eq!(pane_under(&mut stage, at), Some(Pane::Chat), "after");
}

#[test]
fn in_settings_the_hamburger_flips_the_state_with_no_slide() {
    let mut stage = stage();
    stage.seed(false);
    stage
        .shell
        .tabs
        .front_mut()
        .tui
        .switch_shell_app(aura_ui_terminal::ShellApp::Settings);
    stage.draw();
    stage.click(Hit::SideToggle, MouseButton::Left);
    let tui = &stage.shell.tabs.front().tui;
    assert!(!tui.side_column_open());
    assert!(!tui.side_sliding());
    assert!(!stage.shell.dirty(), "no slide frames");

    stage
        .shell
        .tabs
        .front_mut()
        .tui
        .switch_shell_app(aura_ui_terminal::ShellApp::Home);
    stage.draw();
    assert_eq!(layout(&stage).1, None, "Home shows it closed");
}

#[test]
fn the_window_tabs_behind_follow_the_hamburger() {
    let mut stage = stage();
    let (events, _asked) = mpsc::channel(64);
    let restore = vec![vec!["a1".to_owned()], vec!["a3".to_owned()]];
    stage.shell.tabs = Tabs::new(events, stage.shell.tabs.settings(), restore);
    stage.shell.commands([UiCommand::SetAgents(vec![
        aura_ui::events::AgentSummary {
            id: "a1".into(),
            name: "agent01".into(),
            ..Default::default()
        },
        aura_ui::events::AgentSummary {
            id: "a3".into(),
            name: "agent03".into(),
            ..Default::default()
        },
    ])]);
    stage.draw();
    assert!(layout(&stage).1.is_some());

    stage.click(Hit::SideToggle, MouseButton::Left);
    assert!(stage
        .shell
        .tabs
        .iter()
        .all(|tab| !tab.tui.side_column_open()));
    stage.shell.tabs.focus(1);
    stage.draw();
    assert!(
        !stage.shell.tabs.front().tui.side_sliding(),
        "no slide behind"
    );
    assert_eq!(layout(&stage).1, None, "the other tab is closed too");
}
