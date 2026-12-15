//! The first frame, and which commands ask for a frame.

use super::*;

#[test]
fn the_first_frame_fills_the_window_with_the_ui() {
    let mut stage = stage();
    assert!(stage.shell.dirty(), "nothing is drawn yet");
    let scene = stage.shell.frame(stage.now).clone();
    assert!(!stage.shell.dirty());
    assert_eq!((scene.width, scene.height), (1320, 860));
    // Two rows fewer than the window alone holds: the tab bar is above.
    assert_eq!((stage.shell.cols, stage.shell.rows), (155, 45));
    assert!(scene.quads.len() > 500, "{} quads", scene.quads.len());
    let text = stage.shell.text();
    assert_eq!(text.lines().count(), 45);
    assert!(text.contains("No messages yet"), "{text}");
}

#[test]
fn commands_reach_the_tabs_and_ask_for_a_frame() {
    let mut stage = stage();
    stage.seed(false);
    let before = stage.pixels();
    assert!(!stage.shell.dirty());

    stage.shell.commands([
        UiCommand::StartStreaming,
        UiCommand::AppendText("a reply from the agent".into()),
    ]);
    assert!(stage.shell.dirty());
    let after = stage.pixels();
    assert!(stage.shell.shown_text().contains("a reply from the agent"));
    assert!(before != after, "the reply is on screen");
    assert!(stage.shell.take_effects().is_empty());
}

#[test]
fn commands_for_a_chat_off_screen_ask_for_no_frame() {
    let mut stage = stage();
    stage.shell.commands([
        UiCommand::SetAgents(vec![
            agent("a1", "agent01", false),
            agent("a2", "agent02", false),
        ]),
        UiCommand::SetActiveAgent("a1".into()),
    ]);
    stage.shell.frame(stage.now);
    let to = |agent: &str, command| UiCommand::ForAgent {
        agent_id: agent.into(),
        command: Box::new(command),
    };

    stage
        .shell
        .commands([to("a2", UiCommand::TurnStarted { prompt: None })]);
    assert!(stage.shell.dirty(), "the tab bar marks the tab at work");
    let before = stage.shell.frame(stage.now).clone();
    stage.shell.commands([
        to("a2", UiCommand::StartStreaming),
        to("a2", UiCommand::AppendText("off screen".into())),
    ]);
    assert!(!stage.shell.dirty(), "its chat is not on screen");
    assert!(before == *stage.shell.frame(stage.now));

    stage.shell.commands([
        to("a1", UiCommand::StartStreaming),
        to("a1", UiCommand::AppendText("on screen".into())),
    ]);
    assert!(stage.shell.dirty());
}

#[test]
fn a_denser_display_draws_the_same_grid_with_more_pixels() {
    let mut stage = stage();
    stage.shell.frame(stage.now);
    let grid = (stage.shell.cols, stage.shell.rows);
    let cell = stage.shell.metrics.cell;

    stage.shell.resized(Size::new(2640.0, 1720.0), 2.0);
    assert!(stage.shell.dirty());
    let scene = stage.shell.frame(stage.now).clone();
    assert_eq!((scene.width, scene.height), (2640, 1720));
    assert_eq!(stage.shell.metrics.cell.height, cell.height * 2.0);
    assert_eq!(stage.shell.metrics.pad, 12.0, "and the space around it");
    let (cols, rows) = (stage.shell.cols, stage.shell.rows);
    assert!(cols.abs_diff(grid.0) <= 1 && rows.abs_diff(grid.1) <= 1);
}

#[test]
fn frames_on_the_stage_clock_ignore_the_real_time_the_test_takes() {
    let mut stage = stage();
    stage.seed(false);
    let first = stage.pixels();
    // A loaded machine, a second of real time later: the FILES tab has
    // waited for its tree long past saying it loads, on the real clock.
    for tab in stage.shell.tabs.iter_mut() {
        tab.tui.backdate_files_wait(Duration::from_secs(1));
    }
    stage.shell.advance(stage.now);
    stage.shell.dirty = true;
    assert!(
        first == stage.pixels(),
        "the same instant on the stage's clock draws the same frame"
    );
}
