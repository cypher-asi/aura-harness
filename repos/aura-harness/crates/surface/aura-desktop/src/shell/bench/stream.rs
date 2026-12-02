//! A long reply streamed into the chat the window draws (phase 8 of
//! `docs/desktop-native-chat.md`): each settled line is laid out once,
//! and the time from a chunk to its frame stays within a frame of the
//! display (decision 6: 16 ms).
//!
//! The bench: `cargo test --release -p aura-desktop -- --ignored
//! --nocapture native_chat_stream_timings`.

use super::{report, seed, stage, Stage};
use aura_ui::events::UiCommand;
use std::time::{Duration, Instant};

/// A reply of `lines` paragraphs, no two alike.
fn reply(lines: usize) -> String {
    (0..lines)
        .map(|line| format!("Line {line} of the reply says what step {line} found.\n\n"))
        .collect()
}

/// A stage whose chat the window draws, an agent's reply under way.
fn streaming() -> Stage {
    let mut stage = stage();
    seed(&mut stage);
    stage.shell.tabs.front_mut().tui.set_host_chat(true);
    stage.apply([UiCommand::StartStreaming]);
    stage
}

/// What streaming `text` in chunks of `chunk` characters took: each
/// chunk's time to its frame, and the layouts each frame made.
fn stream(stage: &mut Stage, text: &str, chunk: usize) -> (Vec<Duration>, Vec<usize>) {
    let chars: Vec<char> = text.chars().collect();
    let (mut times, mut made) = (Vec::new(), Vec::new());
    for piece in chars.chunks(chunk) {
        let before = stage.shell.painter.chat().layouts_made();
        let t = Instant::now();
        stage
            .shell
            .commands([UiCommand::AppendText(piece.iter().collect())]);
        stage.shell.frame(stage.now);
        times.push(t.elapsed());
        made.push(stage.shell.painter.chat().layouts_made() - before);
    }
    (times, made)
}

#[test]
fn a_streamed_reply_lays_out_each_line_once() {
    let mut stage = streaming();
    let lines = 2_000;
    let text = reply(lines);
    // Twenty lines a chunk: a hundred frames.
    let chunk = text.len() / 100;
    let (_, made) = stream(&mut stage, &text, chunk);
    assert!(stage.shell.tabs.front().tui.chat_view().is_some());
    let total: usize = made.iter().sum();
    // Each line once, the open one again each frame, and the header.
    assert!(
        total <= lines + made.len() * 2 + 8,
        "{total} layouts for {lines} lines over {} frames",
        made.len()
    );
    assert!(total >= lines, "{total} layouts for {lines} lines");
}

/// Chunk-to-frame time while a long reply streams into the native chat.
#[test]
#[ignore = "benchmark"]
fn native_chat_stream_timings() {
    for (lines, chunk) in [(200, 12), (2_000, 48)] {
        let mut stage = streaming();
        let (mut times, made) = stream(&mut stage, &reply(lines), chunk);
        let frames = made.len().max(1);
        report(
            &format!("native chat, {lines} lines in {chunk}-character chunks, chunk to frame"),
            &mut times,
        );
        let p50 = times[times.len() / 2];
        println!(
            "  p50 {:.3} ms; {:.2} layouts a frame, {} in all",
            p50.as_secs_f64() * 1e3,
            made.iter().sum::<usize>() as f64 / frames as f64,
            made.iter().sum::<usize>(),
        );
    }
}
