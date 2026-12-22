//! Mixed channel interactions during a burst of already queued text deltas.
//! Run `cargo test -p aura-ui-terminal --test it streaming_interactions -- --ignored --nocapture`.

use super::bench::Bench;
use super::fixtures::{conversation, id};
use aura_ui_terminal::events::ChannelSummary;
use aura_ui_terminal::{App, UiCommand};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::{Duration, Instant};

fn send(app: &mut App, agent: usize, command: UiCommand) {
    app.process_command(UiCommand::ForAgent {
        agent_id: id(agent),
        command: Box::new(command),
    });
}

fn open(app: &mut App, agent: usize) {
    app.open_channel_by_id(&id(agent));
    assert_eq!(app.active_agent_id(), id(agent));
    app.process_command(UiCommand::SetActiveAgent(id(agent)));
}

fn setup(bench: &mut Bench, entries: usize, count: usize, streaming: bool) {
    let channels = (0..2)
        .map(|i| ChannelSummary {
            id: id(i),
            coordinator_id: id(i),
            slug: format!("room{i}"),
            title: format!("Room {i}"),
            ..ChannelSummary::default()
        })
        .collect();
    bench.app.process_command(UiCommand::SetChannels(channels));
    bench.app.process_command(UiCommand::SetActiveAgent(id(0)));
    for agent in 0..count {
        if agent < 2 {
            bench.load_for(agent, conversation(entries));
        }
        send(
            &mut bench.app,
            agent,
            UiCommand::TurnStarted { prompt: None },
        );
        if streaming {
            send(&mut bench.app, agent, UiCommand::StartStreaming);
        }
    }
    for agent in [1, 0] {
        open(&mut bench.app, agent);
        bench.frame();
    }
}

fn scheduler() -> Option<(u64, u64)> {
    let stat = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    let mut fields = stat.split_whitespace();
    Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
}

fn report(name: &str, samples: &mut [Duration]) {
    samples.sort_unstable();
    let us = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1].as_micros();
    println!("{name} p50/p95 us: {}/{}", us(50), us(95));
}

fn interact(app: &mut App, frame: usize) {
    let key = match frame % 3 {
        0 => KeyCode::Char('x'),
        1 => KeyCode::PageUp,
        _ => return open(app, (frame / 3 + 1) % 2),
    };
    app.handle_key(KeyEvent::new(key, KeyModifiers::NONE));
}

fn burst_commands(count: usize, burst: usize) -> Vec<UiCommand> {
    (0..count * burst)
        .map(|n| UiCommand::ForAgent {
            agent_id: id(n % count),
            command: Box::new(UiCommand::AppendText("go ".into())),
        })
        .collect()
}

#[test]
#[ignore = "load test; run with --ignored --nocapture"]
fn streaming_interactions() {
    let setting = |name, default| super::env_list(name, &[default])[0];
    let count = setting("AURA_LOAD_AGENTS", 64);
    let entries = setting("AURA_PERF_ENTRIES", 300);
    let burst = setting("AURA_BURST", 8);
    let (tx, mut rx) = tokio::sync::mpsc::channel(1024);
    let mut bench = Bench::new();
    bench.app = App::new().with_event_sender(tx);
    assert!(count >= 2);
    setup(&mut bench, entries, count, burst > 0);
    let mut samples = [Vec::new(), Vec::new(), Vec::new()];
    let mut stream = Vec::new();
    let before = scheduler();
    for frame in 0..300 {
        let commands = burst_commands(count, burst);
        let start = Instant::now();
        for command in commands {
            bench.app.process_command(command);
        }
        stream.push(start.elapsed());
        interact(&mut bench.app, frame);
        bench.app.tick();
        bench.frame();
        samples[frame % 3].push(start.elapsed());
        while rx.try_recv().is_ok() {}
        if frame == 0 {
            assert_eq!(bench.app.input(), "x");
        }
        if frame == 1 {
            assert!(bench.app.scroll_offset() > 0);
        }
    }
    if let Some(((cpu, wait), (end, delayed))) = before.zip(scheduler()) {
        println!(
            "loop CPU/wait ms: {}/{}",
            (end - cpu) / 1_000_000,
            (delayed - wait) / 1_000_000
        );
    }
    report("apply", &mut stream);
    for (name, times) in ["type", "scroll", "switch"].into_iter().zip(&mut samples) {
        report(name, times);
    }
    check_replies(&mut bench, burst);
}

fn check_replies(bench: &mut Bench, burst: usize) {
    if burst == 0 {
        return;
    }
    for agent in [1, 0] {
        open(&mut bench.app, agent);
        assert_eq!(
            bench.app.messages().back().map(|message| message.content()),
            Some("go ".repeat(300 * burst).as_str())
        );
    }
}
