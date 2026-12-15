//! The live tail under the native chat's last block (the working line,
//! the running thought's preview and its `show all thinking` row, or a
//! running command's line) is part of the conversation: it sits a gap
//! under the last block and scrolls with it. Scrolled up, it goes off
//! the screen with the last block and never paints over the history;
//! following the end, it shows under the last block as it grows.

use super::native_follow::{view, with_notes, ON};
use super::*;
use aura_ui::events::ToolData;

/// [`with_notes`] with a turn under way whose model thinks `lines`
/// lines, at the chat's end.
fn thinking(lines: usize) -> Stage {
    let mut stage = with_notes();
    stage.shell.commands([
        UiCommand::TurnStarted { prompt: None },
        UiCommand::StartThinking,
        UiCommand::AppendThinking(thought(0, lines)),
    ]);
    stage.draw();
    stage.draw();
    stage
}

/// [`with_notes`] with a turn under way running a command.
fn running_command() -> Stage {
    let mut stage = with_notes();
    stage.shell.commands([
        UiCommand::TurnStarted { prompt: None },
        UiCommand::ShowTool(ToolData {
            id: "t1".into(),
            name: "run_command".into(),
            args: r#"{"shell_script":"cargo test --workspace"}"#.into(),
        }),
    ]);
    stage.draw();
    stage.draw();
    stage
}

/// Lines `from..from + count` of a thought, a line each.
fn thought(from: usize, count: usize) -> String {
    (from..from + count)
        .map(|i| format!("idea {i:02}\n"))
        .collect()
}

/// Scroll the chat up `rows` grid rows and draw it.
fn scroll_up(stage: &mut Stage, rows: usize) {
    stage.shell.tabs.front_mut().tui.scroll_up(rows);
    stage.draw();
    stage.draw();
}

/// Where the tail should start: a gap under the conversation's last
/// block, when that block shows.
fn under_last(stage: &Stage) -> Option<f32> {
    let last = view(stage).doc.blocks.last().expect("a block").id;
    let gap = stage.shell.metrics.cell.height;
    Some(stage.shell.painter.chat().bottom_of(last)? + gap)
}

/// Assert the tail, when painted, starts a gap under the conversation's
/// last block and no block shows below its top: it overlaps nothing.
fn assert_in_place(stage: &Stage, case: &str) {
    let chat = stage.shell.painter.chat();
    let Some((top, _)) = chat.tail_band() else {
        return;
    };
    let want = under_last(stage).unwrap_or_else(|| panic!("{case}: painted, no last block"));
    assert!(
        (top - want).abs() < ON,
        "{case}: the tail at {top}, not {want}"
    );
    for block in &view(stage).doc.blocks {
        if let Some(bottom) = chat.bottom_of(block.id) {
            assert!(
                bottom <= top + ON,
                "{case}: block {} under the tail",
                block.id
            );
        }
    }
}

/// Assert nothing of the tail is painted, nor its thought row clickable.
fn assert_off_screen(stage: &Stage, case: &str) {
    assert!(!view(stage).following, "{case}: scrolled up");
    assert!(!view(stage).tail.is_empty(), "{case}: a turn is under way");
    let chat = stage.shell.painter.chat();
    assert_eq!(chat.tail_band(), None, "{case}: the tail is painted");
    assert_eq!(chat.thought_point(), None, "{case}: its row is clickable");
}

#[test]
fn scrolled_up_the_thinking_tail_is_off_screen_with_the_last_block() {
    let mut stage = thinking(12);
    assert!(
        stage.shell.painter.chat().tail_band().is_some(),
        "shown at the end"
    );
    scroll_up(&mut stage, 60);
    assert_off_screen(&stage, "thinking");
}

#[test]
fn scrolled_up_a_running_command_line_is_off_screen_with_the_last_block() {
    let mut stage = running_command();
    let working: String = (view(&stage).tail.first().expect("the working line").spans)
        .iter()
        .map(|span| span.content.as_ref())
        .collect();
    assert!(working.contains("Running"), "{working}");
    assert!(
        stage.shell.painter.chat().tail_band().is_some(),
        "shown at the end"
    );
    scroll_up(&mut stage, 60);
    assert_off_screen(&stage, "a running command");
}

#[test]
fn scrolling_up_row_by_row_the_tail_moves_with_the_last_block() {
    for (case, mut stage) in [("thinking", thinking(12)), ("command", running_command())] {
        let mut painted = 0;
        let mut left = false;
        for row in 1..=30 {
            scroll_up(&mut stage, 1);
            let case = format!("{case}, {row} rows up");
            assert_in_place(&stage, &case);
            match stage.shell.painter.chat().tail_band() {
                Some(_) => painted += 1,
                None => left = true,
            }
        }
        assert!(painted > 0, "{case}: the tail showed while scrolling");
        assert!(left, "{case}: the tail left the screen");
    }
}

#[test]
fn scrolled_up_the_view_holds_still_as_the_thought_grows() {
    let mut stage = thinking(3);
    scroll_up(&mut stage, 60);
    let first = view(&stage).doc.blocks[20].id;
    let chat = stage.shell.painter.chat();
    let before = chat.top_of(first).expect("a note in the middle shows");
    for more in 0..4 {
        stage
            .shell
            .commands([UiCommand::AppendThinking(thought(3 + more * 2, 2))]);
        stage.draw();
        stage.draw();
        let chat = stage.shell.painter.chat();
        let now = chat.top_of(first).expect("still shows");
        assert!((now - before).abs() < ON, "moved from {before} to {now}");
        assert_off_screen(&stage, "growing");
    }
}

#[test]
fn following_the_tail_shows_under_the_last_block_as_it_grows() {
    let mut stage = thinking(1);
    for more in 0..6 {
        let case = format!("{} lines thought", 1 + more);
        assert!(view(&stage).following, "{case}: following");
        let chat = stage.shell.painter.chat();
        let (top, bottom) = chat.body();
        let (start, end) = chat.tail_band().expect("the tail shows");
        assert!(start >= top && end <= bottom + ON, "{case}: {start}..{end}");
        assert!(chat.thought_point().is_some(), "{case}: its row shows");
        assert_in_place(&stage, &case);
        stage
            .shell
            .commands([UiCommand::AppendThinking(thought(1 + more, 1))]);
        stage.draw();
        stage.draw();
    }
}
