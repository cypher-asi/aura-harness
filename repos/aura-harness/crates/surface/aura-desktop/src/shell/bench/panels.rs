//! A side panel's list drawn from its view and from the grid.

use super::{report, stage, Stage};
use crate::geom::Point;
use crate::shell::snapshot::{on_row, on_trace};
use aura_ui::events::{TraceNode, UiCommand};
use aura_ui_terminal::{PaneTab, SidePanelTab};
use std::time::{Duration, Instant};
use winit::event::MouseScrollDelta;

/// The most steps TRACE keeps.
const FULL: usize = 300;

/// A notch of the wheel at `over`, on TRACE, and its frame, up its
/// length and back down.
fn wheel_frames(stage: &mut Stage, over: Point) -> Vec<Duration> {
    stage.shell.pointer_moved(over);
    let mut frames = Vec::new();
    for notches in [1.0, -1.0] {
        for _ in 0..FULL / 3 {
            let t = Instant::now();
            let delta = MouseScrollDelta::LineDelta(0.0, notches);
            stage.shell.wheel(delta, stage.now);
            stage.shell.frame(stage.now);
            frames.push(t.elapsed());
        }
    }
    frames
}

/// A step arriving on TRACE and its frame, `count` times.
fn step_frames(stage: &mut Stage, count: usize) -> Vec<Duration> {
    (0..count)
        .map(|n| {
            let node = TraceNode {
                id: format!("m{n:03}"),
                kind: "tool_call".into(),
                label: "read_file".into(),
                detail: format!("crates/aura-kernel/src/more_{n:03}.rs"),
                seq: u64::try_from(FULL + n).ok(),
                ..TraceNode::default()
            };
            let step = UiCommand::GraphUpsert {
                run_id: "run-a1".into(),
                nodes: vec![node],
            };
            let t = Instant::now();
            stage.shell.commands([UiCommand::ForAgent {
                agent_id: "a1".into(),
                command: Box::new(step),
            }]);
            stage.shell.frame(stage.now);
            t.elapsed()
        })
        .collect()
}

/// TRACE full, with its list drawn from its view and then from the grid:
/// the wheel scrolling it, a frame a notch, and steps arriving, a frame
/// a step.
#[test]
#[ignore = "benchmark"]
fn side_panel_timings() {
    for (way, views) in [("from its view", true), ("from the grid", false)] {
        let mut stage = stage();
        on_trace(&mut stage, FULL);
        // Its rows are where its view put them, either way it is drawn.
        stage.shell.tabs.front_mut().tui.set_host_panels(true);
        stage.shell.frame(stage.now);
        let over = on_row(&stage, PaneTab::Side(SidePanelTab::Trace), 2);
        stage.shell.tabs.front_mut().tui.set_host_panels(views);
        let mut wheel = wheel_frames(&mut stage, over);
        assert_eq!(!stage.shell.lists.is_empty(), views, "TRACE drawn {way}");
        report(
            &format!("TRACE {way}: a notch of the wheel and its frame"),
            &mut wheel,
        );
        let mut steps = step_frames(&mut stage, 100);
        report(
            &format!("TRACE {way}: a new step and its frame"),
            &mut steps,
        );
    }
}
