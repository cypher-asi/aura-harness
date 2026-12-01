//! The side panels' lists and documents drawn from their views paint
//! exactly what the grid's cells did. Each screen is painted both ways,
//! nothing kept, and compared pixel for pixel; then from a grid with
//! nothing under the panels, which must not change a pixel either. With
//! `AURA_DESKTOP_SNAPSHOTS` set, a screen that differs is saved both
//! ways, with a picture of the pixels that differ.

use super::fixtures::session;
use super::support::snapshot;
use crate::geom::{Point, Size};
use crate::raster;
use crate::shell::tests::{afresh_from, stage, Stage};
use crate::shell::Shell;
use crate::tab_bar;
use aura_ui::events::{
    ProcessKind, ProcessStatus, ProcessSummary, TraceNode, TraceNodeStatus, UiCommand,
};
use aura_ui_terminal::components::CellState;
use aura_ui_terminal::view::{ListRow, ListView, PaneView};
use aura_ui_terminal::{ListBand, PaneTab, RecordsTab, SidePanelTab};
use ratatui::buffer::Cell;
use winit::event::{MouseButton, MouseScrollDelta};

const MEMBERS: PaneTab = PaneTab::Records(RecordsTab::Members);
const TRACE: PaneTab = PaneTab::Side(SidePanelTab::Trace);

/// Draw the screen, then check it paints the same from the panels' views
/// as from the grid, and that the panels are painted from their views.
pub(super) fn same_both_ways(name: &str, h: &mut Stage) {
    h.shell.frame(h.now);
    let shell = &h.shell;
    assert!(
        !shell.lists.is_empty(),
        "{name}: no panel drawn from a view"
    );
    let native = afresh_from(shell, (&shell.cells, &shell.lists));
    let grid = afresh_from(shell, (&shell.cells, &[]));
    if native != grid {
        save_diff(name, shell, &native, &grid);
        let off = native.chunks(4).zip(grid.chunks(4)).filter(|(a, b)| a != b);
        panic!("{name}: {} pixels differ from the grid's", off.count());
    }
    let blank = blank_lists(shell);
    assert!(
        afresh_from(shell, (&blank, &shell.lists)) == native,
        "{name}: a panel is painted from the grid's cells"
    );
    snapshot(name, h);
}

/// The band `view` is drawn in, among `bands`: panels side by side may
/// start their bands on the same row.
pub(super) fn band_of<'a>(bands: &'a [ListBand], view: &PaneView) -> Option<&'a ListBand> {
    bands
        .iter()
        .find(|b| b.rows.start == view.rows.y && b.columns.contains(&view.rows.x))
}

/// The grid with nothing in the rows of the panels drawn from their
/// views, but for rows something was drawn over.
fn blank_lists(shell: &Shell) -> Vec<Cell> {
    let mut cells = shell.cells.clone();
    let cols = usize::from(shell.cols);
    let tui = &shell.tabs.front().tui;
    for view in tui.pane_views() {
        let band = band_of(tui.list_bands(), view);
        let rows = view.rows.y..view.rows.bottom();
        for y in rows.filter(|&y| band.is_none_or(|b| b.covered(y).next().is_none())) {
            for x in view.rows.x..view.rows.right() {
                if let Some(cell) = cells.get_mut(usize::from(y) * cols + usize::from(x)) {
                    cell.reset();
                }
            }
        }
    }
    cells
}

/// With `AURA_DESKTOP_SNAPSHOTS` set, save screen `name` painted from the
/// views and from the grid, and the pixels that differ in magenta.
fn save_diff(name: &str, shell: &Shell, native: &[u8], grid: &[u8]) {
    let Some(dir) = std::env::var_os("AURA_DESKTOP_SNAPSHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("snapshot dir");
    let scene = shell.painter.scene();
    let diff: Vec<u8> = native
        .chunks(4)
        .zip(grid.chunks(4))
        .flat_map(|(a, b)| {
            if a == b {
                [b[0] / 4, b[1] / 4, b[2] / 4, 255]
            } else {
                [255, 0, 255, 255]
            }
        })
        .collect();
    for (way, pixels) in [("views", native), ("grid", grid), ("diff", &diff[..])] {
        let image = raster::png(scene.width, scene.height, pixels);
        std::fs::write(dir.join(format!("{name}-{way}.png")), image).expect("write snapshot");
    }
}

/// The view of what `tab` shows.
pub(super) fn view_of(h: &Stage, tab: PaneTab) -> PaneView {
    let views = h.shell.tabs.front().tui.pane_views();
    let view = views.iter().find(|view| view.tab == tab);
    view.expect("the panel is drawn from its view").clone()
}

/// The list `tab` shows.
pub(super) fn list_of(h: &Stage, tab: PaneTab) -> ListView {
    let view = view_of(h, tab);
    view.list().expect("the tab shows a list").clone()
}

/// The window point in the middle of the `k`th row drawn of the list
/// `tab` shows, at the list's taller pitch.
pub fn on_row(h: &Stage, tab: PaneTab, k: u16) -> Point {
    let view = view_of(h, tab);
    let band = band_of(h.shell.tabs.front().tui.list_bands(), &view);
    let tall = f32::from(band.expect("the list is drawn taller").tall);
    let (cell, area) = (h.shell.metrics.cell, h.shell.grid_area());
    let origin = h.shell.metrics.origin(area, h.shell.cols);
    let top = origin.y + tab_bar::height(&h.shell.metrics) + f32::from(view.rows.y) * cell.height;
    Point::new(
        origin.x + (f32::from(view.rows.x) + 8.0) * cell.width,
        top + (f32::from(k) + 0.5) * tall,
    )
}

/// The kernel's session with a reviewer at work, on MEMBERS.
fn members(h: &mut Stage) {
    session(h);
    let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or_default();
    h.apply([UiCommand::SetProcesses(vec![ProcessSummary {
        id: "task:a2".into(),
        kind: ProcessKind::Task,
        label: "Reviewer (reviewer)".into(),
        detail: "Review the README change".into(),
        status: ProcessStatus::Running,
        owner_agent_id: "a1".into(),
        owner_name: "Agent01".into(),
        started_ms: now - 12_000,
        jump_agent_id: "a2".into(),
        killable: true,
        ..ProcessSummary::default()
    }])]);
    h.shell.tabs.front_mut().tui.select_pane_tab(MEMBERS);
}

/// The session with `steps` steps of the agent on screen, a few failed,
/// warned or at work, on TRACE.
pub fn on_trace(h: &mut Stage, steps: usize) {
    session(h);
    let tools = ["read_file", "run_command", "edit_file", "decide"];
    let nodes = (0..steps)
        .map(|n| TraceNode {
            id: format!("n{n:02}"),
            kind: if n % 4 == 3 { "decision" } else { "tool_call" }.into(),
            label: tools[n % 4].into(),
            detail: format!("crates/aura-kernel/src/step_{n:02}.rs"),
            status: match n % 9 {
                4 => TraceNodeStatus::Error,
                6 => TraceNodeStatus::Warn,
                8 => TraceNodeStatus::Pending,
                _ => TraceNodeStatus::Ok,
            },
            seq: u64::try_from(n + 1).ok(),
            ..TraceNode::default()
        })
        .collect();
    h.apply([UiCommand::ForAgent {
        agent_id: "a1".into(),
        command: Box::new(UiCommand::GraphUpsert {
            run_id: "run-a1".into(),
            nodes,
        }),
    }]);
    h.shell.tabs.front_mut().tui.select_pane_tab(TRACE);
}

#[test]
fn members_paint_from_their_view_as_from_the_grid() {
    let mut h = stage();
    members(&mut h);
    same_both_ways("panels-members", &mut h);

    h.shell.pointer_moved(on_row(&h, MEMBERS, 1));
    h.shell.frame(h.now);
    assert_eq!(member_states(&h), [CellState::Normal, CellState::Hovered]);
    same_both_ways("panels-members-hovered", &mut h);

    // A click shows the reviewer's process over the chat, which lights
    // its row.
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    h.shell.pointer_moved(on_row(&h, MEMBERS, 0));
    h.shell.frame(h.now);
    assert_eq!(member_states(&h), [CellState::Hovered, CellState::Selected]);
    same_both_ways("panels-members-shown", &mut h);
}

/// The states MEMBERS' rows are drawn in.
fn member_states(h: &Stage) -> Vec<CellState> {
    let list = list_of(h, MEMBERS);
    let items = list.rows.iter().filter_map(ListRow::item);
    items.map(|item| item.state).collect()
}

#[test]
fn trace_paints_from_its_view_as_from_the_grid_as_it_scrolls() {
    let mut h = stage();
    on_trace(&mut h, 40);
    same_both_ways("panels-trace", &mut h);
    let first = list_of(&h, TRACE).first;

    h.shell.pointer_moved(on_row(&h, TRACE, 2));
    // Up from the newest steps, or down from the oldest.
    let notches = if first == 0 { -1.0 } else { 1.0 };
    for _ in 0..3 {
        let delta = MouseScrollDelta::LineDelta(0.0, notches);
        h.shell.wheel(delta, h.now);
        h.shell.frame(h.now);
    }
    assert_ne!(list_of(&h, TRACE).first, first, "the wheel scrolled it");
    same_both_ways("panels-trace-scrolled", &mut h);
}

#[test]
fn a_notice_over_trace_still_comes_from_the_grid() {
    let mut h = stage();
    on_trace(&mut h, 40);
    let words: Vec<String> = (0..40).map(|n| format!("word{n}")).collect();
    h.shell.copied(0, Err(words.join(" ")));
    h.shell.frame(h.now);
    let view = view_of(&h, TRACE);
    let band = band_of(h.shell.tabs.front().tui.list_bands(), &view);
    let band = band.expect("TRACE is drawn taller");
    assert!(
        band.rows.clone().any(|y| band.covered(y).next().is_some()),
        "the notice's box is over the list"
    );
    same_both_ways("panels-trace-notice", &mut h);
}

#[test]
fn a_narrow_window_paints_its_lists_from_their_views_as_from_the_grid() {
    let mut h = stage();
    on_trace(&mut h, 40);
    h.shell.resized(Size::new(1000.0, 640.0), 1.0);
    same_both_ways("panels-trace-narrow", &mut h);
}
