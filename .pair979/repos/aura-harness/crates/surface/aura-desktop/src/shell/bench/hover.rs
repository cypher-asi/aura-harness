//! The pointer swept down the TO-DO drawer's items and QUEUE's entries,
//! a few pixels at a time, as a hand moves it: what each move took,
//! whether it asked for a frame, and whether a frame drawn right after
//! it looked different. A move whose look changed but asked for no
//! frame leaves its highlight on screen only when something else asks
//! for one, which is a hover that lags.

use super::{report, stage, Stage};
use crate::geom::Point;
use crate::tab_bar;
use aura_ui::events::UiCommand;
use aura_ui::events::{AgentSummary, ChannelSummary, QueuedItemView, TodoState, TodoView};
use aura_ui_terminal::{AgentsTab, PaneTab};
use std::time::{Duration, Instant};

/// Pixels the pointer moves between two events.
const STEP: f32 = 2.0;
/// Grid rows the sweep covers below the panel's header.
const SWEEP_ROWS: u16 = 16;

/// `#zode` open with its coordinator's eight to-dos, each given to a
/// member a click opens.
fn channel_with_todos() -> Stage {
    let member = |id: &str, code: &str| AgentSummary {
        id: id.into(),
        name: format!("rust-engineer {code}"),
        code: Some(code.into()),
        definition: Some("rust-engineer".into()),
        ..AgentSummary::default()
    };
    let todos = (0..8)
        .map(|i| TodoView {
            id: None,
            content: format!("Chore {i} "),
            state: TodoState::Pending,
            assignee: Some(if i % 2 == 0 { "RE37" } else { "RE38" }.into()),
            task: None,
            proof: None,
            blocked_by: None,
            ready: false,
        })
        .collect();
    let mut stage = stage();
    stage.seed(false);
    let members = vec![
        member("a1", "CO1"),
        member("re37", "RE37"),
        member("re38", "RE38"),
    ];
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![ChannelSummary {
            id: "c1".into(),
            slug: "zode".into(),
            coordinator_id: "a1".into(),
            members,
            ..ChannelSummary::default()
        }])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage.shell.commands([UiCommand::SetTodos(todos)]);
    stage
}

/// A chat with eight messages queued.
fn eight_queued() -> Stage {
    let queue = (1..=8)
        .map(|id| QueuedItemView {
            id,
            text: format!("queued message {id}"),
            editable: true,
            urgent: false,
        })
        .collect();
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([UiCommand::SetQueue(queue)]);
    stage
}

/// The window point at the top left of the cell where `needle` starts.
fn point_of(stage: &Stage, needle: &str) -> Point {
    let text = stage.shell.text();
    let (row, column) = text
        .lines()
        .enumerate()
        .find_map(|(row, line)| Some((row, line[..line.find(needle)?].chars().count())))
        .unwrap_or_else(|| panic!("{needle} is drawn"));
    let (cell, area) = (stage.shell.metrics.cell, stage.shell.grid_area());
    let origin = stage.shell.metrics.origin(area, stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    #[allow(clippy::cast_precision_loss)]
    Point::new(
        origin.x + (column as f32 + 2.5) * cell.width,
        origin.y + bar + row as f32 * cell.height,
    )
}

/// What a sweep took and asked for.
#[derive(Default)]
struct Sweep {
    moves: Vec<Duration>,
    frames: Vec<Duration>,
    /// Moves after which a frame looked different
    changed: usize,
    /// Of those, the ones that asked for the frame
    asked: usize,
    /// Moves that asked for a frame that looked the same
    wasted: usize,
}

/// Sweep the pointer down from `needle`'s row, probing each move with a
/// frame of its own.
fn sweep(stage: &mut Stage, needle: &str) -> Sweep {
    stage.shell.frame(stage.now);
    let from = point_of(stage, needle);
    let span = f32::from(SWEEP_ROWS) * stage.shell.metrics.cell.height;
    let mut sweep = Sweep::default();
    let mut y = from.y;
    while y < from.y + span {
        stage.shell.dirty = false;
        let t = Instant::now();
        stage.shell.pointer_moved(Point::new(from.x, y));
        sweep.moves.push(t.elapsed());
        let asked = stage.shell.dirty();
        // Probe: draw the frame whether or not it was asked for.
        stage.shell.dirty = true;
        let t = Instant::now();
        stage.shell.frame(stage.now);
        sweep.frames.push(t.elapsed());
        let changed = stage.shell.painter.built() > 0;
        sweep.changed += usize::from(changed);
        sweep.asked += usize::from(changed && asked);
        sweep.wasted += usize::from(asked && !changed);
        y += STEP;
    }
    sweep
}

fn print_sweep(label: &str, mut sweep: Sweep) {
    report(&format!("{label}: a pointer move"), &mut sweep.moves);
    report(&format!("{label}: the frame after it"), &mut sweep.frames);
    println!(
        "{label}: {} moves, {} changed the look, {} of those asked for a frame \
         ({} missed), {} asked for nothing new",
        sweep.moves.len(),
        sweep.changed,
        sweep.asked,
        sweep.changed - sweep.asked,
        sweep.wasted,
    );
}

/// The pointer down the TO-DO drawer and down QUEUE.
#[test]
#[ignore = "benchmark"]
fn hover_timings() {
    let mut todos = channel_with_todos();
    print_sweep("TO-DO", sweep(&mut todos, "TO-DO"));
    let mut queue = eight_queued();
    print_sweep("QUEUE", sweep(&mut queue, "queued message 1"));
}
