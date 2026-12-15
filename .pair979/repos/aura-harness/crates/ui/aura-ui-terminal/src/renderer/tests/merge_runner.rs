//! The merge runner's panel over the chat: what the runner does now and
//! did lately, then each run with its steps and its whole output as it
//! comes, following the bottom until scrolled up.

use super::channel_queue::{entry, send_queue, zode_queue};
use super::channels::channels_app;
use super::*;
use crate::events::{
    ChannelCommand, MergeEntryView, MergeLiveView, MergeQueueView, MergeStateView, RunOutput,
    UiCommand,
};

const STARTED_AT: &str = "2024-11-27T20:40:00Z";

/// `#zode`'s queue: `q3` (feat/lexer) under test on a cloud runner,
/// `q2` failed, `q1` landed, and `q9` waiting.
fn runner_queue() -> MergeQueueView {
    let mut queue = zode_queue();
    let started = |entry: &mut MergeEntryView| entry.started_at = Some(STARTED_AT.to_string());
    for entry in &mut queue.entries {
        started(entry);
    }
    queue.entries[0].tested_on = Some("aura-queue-8ca3".to_string());
    queue.entries[0].pr = Some("https://github.com/o/zode/pull/424".to_string());
    queue
        .entries
        .insert(0, entry("q9", "feat/tokens", MergeStateView::Queued));
    queue.runner =
        Some("Merges are tested and land on the cloud runner aura-queue-8ca3.".to_string());
    queue.live = vec![MergeLiveView {
        id: "q3".to_string(),
        running: true,
        started: Some(chrono::Utc::now().timestamp() - 60),
        heard: Some(chrono::Utc::now().timestamp()),
        ..MergeLiveView::default()
    }];
    queue
}

fn output(app: &mut crate::App, entry_id: &str, text: &str) {
    app.process_command(UiCommand::Channel(ChannelCommand::MergeRunnerOutput {
        channel_id: "c1".to_string(),
        entry_id: entry_id.to_string(),
        output: RunOutput {
            attempt: 1,
            text: text.to_string(),
            skipped: 0,
            restart: false,
            path: Some(format!("/work/logs/{entry_id}-1.log")),
        },
    }));
}

/// `#zode` open with its merge runner's panel over the chat.
fn panel_app() -> crate::App {
    let mut app = channels_app();
    app.open_channel_by_id("c1");
    send_queue(&mut app, runner_queue());
    app.open_merge_runner();
    app
}

fn find(rows: &[String], needle: &str) -> usize {
    rows.iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
}

#[test]
fn the_panel_is_headed_with_its_runner_instances_code() {
    use crate::events::{ProgrammedAgent, ProgrammedInstance, UiCommand};
    let mut app = panel_app();
    let mut instance = ProgrammedInstance::new(ProgrammedAgent::MergeRunner, "MRU3", "/r", "zode");
    instance.channels = vec!["c1".to_string()];
    app.process_command(UiCommand::SetProgrammedInstances(vec![instance]));
    let rows = render_rows_sized(&mut app, 140, 60);
    find(&rows, "MRU3 · PROGRAMMED · #ZODE");
}

#[test]
fn test_the_panel_says_what_runs_where_what_waits_and_what_happened() {
    let mut app = panel_app();
    // It opens at its bottom, its runway under its end: read it from its
    // top.
    render_rows_sized(&mut app, 140, 60);
    app.scroll_detail_up(usize::MAX);
    let rows = render_rows_sized(&mut app, 140, 60);
    find(&rows, "MERGE RUNNER");
    find(&rows, "MRU · PROGRAMMED · #ZODE");
    find(&rows, "Merges are tested and land on the cloud runner");
    let now = find(&rows, "Now");
    assert!(rows[now].contains("q3 lexer"), "{}", rows[now]);
    let waiting = find(&rows, "Waiting");
    assert!(rows[waiting].contains("1: q9 tokens"), "{}", rows[waiting]);
    let recent = find(&rows, "RECENT");
    let landed = find(&rows, "q1 readme landed 9f8e7d6");
    let failed = find(&rows, "q2 escapes failed: cargo test failed");
    assert!(recent < landed && recent < failed);
    let queued = find(&rows, "q9 tokens queued by RE36");
    assert!(queued > recent, "{queued} {recent}");
}

#[test]
fn test_each_run_shows_its_output_as_it_comes_with_where_the_full_log_is() {
    let mut app = panel_app();
    let rows = render_rows_sized(&mut app, 140, 60);
    let heading = find(&rows, "q3 lexer");
    assert!(rows[heading..]
        .iter()
        .any(|row| row.contains("No output yet.")));

    output(
        &mut app,
        "q3",
        "── q3 · feat/lexer\nrunning 2115 tests\ntest lexer::a ... o",
    );
    output(&mut app, "q3", "k\n");
    let rows = render_rows_sized(&mut app, 140, 60);
    let heading = rows
        .iter()
        .rposition(|row| row.contains("q3 lexer"))
        .unwrap_or(0);
    let tail = &rows[heading..];
    let has = |needle: &str| tail.iter().any(|row| row.contains(needle));
    assert!(has("#424 · RE36 · aura-queue-8ca3"), "{}", tail.join("\n"));
    assert!(has("full log /work/logs/q3-1.log"), "{}", tail.join("\n"));
    assert!(has("running 2115 tests"));
    assert!(has("test lexer::a ... ok"));
}

#[test]
fn test_a_finished_run_shows_its_last_lines_and_counts_the_rest() {
    let mut app = panel_app();
    let many: String = (1..=100).map(|n| format!("line {n}\n")).collect();
    output(&mut app, "q2", &many);
    // Wide enough that the chat's text column holds the whole `OUTPUT`
    // line.
    let rows = render_rows_sized(&mut app, 200, 200);
    let shown = crate::renderer::merge_runner::FINISHED_LINES;
    let left_out = 100 - shown;
    find(
        &rows,
        &format!("{left_out} earlier lines · full log /work/logs/q2-1.log"),
    );
    find(&rows, "line 100");
    assert!(!rows
        .iter()
        .any(|row| row.trim_end().ends_with(&format!("line {left_out}"))));
}

#[test]
fn test_the_panel_follows_new_output_until_scrolled_up() {
    let mut app = panel_app();
    let many: String = (1..=300).map(|n| format!("out {n}\n")).collect();
    output(&mut app, "q3", &many);
    let rows = render_rows_sized(&mut app, 140, 40);
    find(&rows, "out 300");

    app.scroll_detail_up(50);
    let _ = render_rows_sized(&mut app, 140, 40);
    output(&mut app, "q3", "out 301\n");
    let rows = render_rows_sized(&mut app, 140, 40);
    assert!(!rows.iter().any(|row| row.contains("out 301")));
    find(&rows, "more below, End follows");

    app.scroll_detail_down(usize::MAX);
    output(&mut app, "q3", "out 302\n");
    let rows = render_rows_sized(&mut app, 140, 40);
    find(&rows, "out 302");
}

#[test]
fn test_the_followed_panel_ends_on_the_chats_runway() {
    let mut app = panel_app();
    let many: String = (1..=300).map(|n| format!("out {n}\n")).collect();
    output(&mut app, "q3", &many);
    let body = render_detail_body(&mut app, 140, 40);
    let runway = crate::app::least_runway(body.len());
    let shown = body.join("\n");
    assert!(runway > 0);
    assert_eq!(blank_rows_under(&body), runway, "{shown}");
    assert!(
        body[body.len() - 1 - runway].ends_with("out 300"),
        "{shown}"
    );
}
