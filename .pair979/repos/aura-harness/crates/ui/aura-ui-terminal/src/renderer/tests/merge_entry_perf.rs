//! Where the time goes in a merge's live run view (the panel a QUEUE
//! row opens over the chat) and in the merge runner panel, on a run of
//! many lines. Ignored by default; run with
//!
//! ```text
//! cargo test --release -p aura-ui-terminal --lib merge_entry_perf -- --ignored --nocapture
//! ```
//!
//! `AURA_PERF_LINES` lists the run sizes to try (default `5000,20000`).
//! Each figure is the best of [`RUNS`] fresh apps.

use super::channel_queue::{queue_app, send_queue, zode_queue};
use crate::events::{ChannelCommand, MergeLiveView, MergeStateView, RunOutput, UiCommand};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::time::{Duration, Instant};

const RUNS: usize = 3;
const WIDTH: u16 = 200;
const HEIGHT: u16 = 60;
/// Scroll and follow steps averaged over.
const STEPS: u32 = 30;

/// Line `n` of a cargo test run: test results, some longer than the
/// panel, and `Running` lines with long paths.
fn run_line(n: usize) -> String {
    match n % 50 {
        0 => format!(
            "     Running unittests src/lib.rs (/home/boxd/aura-queue/work/target/debug/deps/aura_exec_tools-e12e92ecc2c1808c{n})"
        ),
        7 => format!(
            "test tree::a_combination_failing_at_the_root_lands_the_group_before_the_one_that_breaks_it_{n} ... ok"
        ),
        _ => format!("test module_{}::case_{n} ... ok", n % 37),
    }
}

fn run_text(from: usize, count: usize) -> String {
    (from..from + count).map(|n| run_line(n) + "\n").collect()
}

fn output(app: &mut crate::App, text: String) -> Duration {
    let start = Instant::now();
    app.process_command(UiCommand::Channel(ChannelCommand::MergeRunnerOutput {
        channel_id: "c1".to_string(),
        entry_id: "q3".to_string(),
        output: RunOutput {
            attempt: 1,
            text,
            path: Some("/work/logs/q3-1.log".to_string()),
            ..RunOutput::default()
        },
    }));
    start.elapsed()
}

struct Bench {
    app: crate::App,
    theme: crate::Theme,
    terminal: Terminal<TestBackend>,
}

impl Bench {
    /// `#zode` on QUEUE with `q3` under test.
    fn new() -> Self {
        let mut app = queue_app();
        let mut queue = zode_queue();
        for entry in &mut queue.entries {
            entry.started_at = Some("2024-11-27T20:40:00Z".to_string());
        }
        assert_eq!(queue.entries[0].state, MergeStateView::Running);
        queue.live = vec![MergeLiveView {
            id: "q3".to_string(),
            running: true,
            started: Some(chrono::Utc::now().timestamp() - 60),
            heard: Some(chrono::Utc::now().timestamp()),
            ..MergeLiveView::default()
        }];
        send_queue(&mut app, queue);
        Self {
            app,
            theme: crate::Theme::cyber(),
            terminal: Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap(),
        }
    }

    fn frame(&mut self) -> Duration {
        let start = Instant::now();
        self.terminal
            .draw(|f| super::super::render(f, &mut self.app, &self.theme))
            .unwrap();
        start.elapsed()
    }

    fn resize(&mut self, width: u16) {
        self.terminal = Terminal::new(TestBackend::new(width, HEIGHT)).unwrap();
    }
}

#[derive(Default)]
struct Timings {
    apply: Vec<Duration>,
    open: Vec<Duration>,
    idle: Vec<Duration>,
    scroll: Vec<Duration>,
    follow: Vec<Duration>,
    expand: Vec<Duration>,
    runner: Vec<Duration>,
}

fn best(times: &[Duration]) -> String {
    let best = times.iter().min().copied().unwrap_or_default();
    format!("{:.2} ms", best.as_secs_f64() * 1000.0)
}

fn one_run(lines: usize, timings: &mut Timings) {
    let mut bench = Bench::new();
    bench.app.open_merge_entry("q3");
    timings
        .apply
        .push(output(&mut bench.app, run_text(0, lines)));
    timings.open.push(bench.frame());
    timings.idle.push(bench.frame());

    let start = Instant::now();
    for _ in 0..STEPS {
        bench.app.scroll_detail_down(40);
        bench.frame();
    }
    timings.scroll.push(start.elapsed() / STEPS);

    bench.app.scroll_detail_down(usize::MAX / 2);
    bench.frame();
    let start = Instant::now();
    for step in 0..STEPS as usize {
        output(&mut bench.app, run_text(lines + step * 20, 20));
        bench.frame();
    }
    timings.follow.push(start.elapsed() / STEPS);

    bench.resize(WIDTH - 60);
    timings.expand.push(bench.frame());

    bench.resize(WIDTH);
    bench.app.close_detail();
    bench.app.open_merge_runner();
    bench.frame();
    timings.runner.push(bench.frame());
}

#[test]
#[ignore = "load test; run with --ignored --nocapture"]
fn merge_entry_perf() {
    let sizes = std::env::var("AURA_PERF_LINES").ok().map_or_else(
        || vec![5000, 20000],
        |v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect(),
    );
    println!("| Lines | Apply | Open | Idle | Scroll | Follow | Expand | Runner panel |");
    println!("|------:|------:|-----:|-----:|-------:|-------:|-------:|-------------:|");
    for lines in sizes {
        let mut timings = Timings::default();
        for _ in 0..RUNS {
            one_run(lines, &mut timings);
        }
        println!(
            "| {lines} | {} | {} | {} | {} | {} | {} | {} |",
            best(&timings.apply),
            best(&timings.open),
            best(&timings.idle),
            best(&timings.scroll),
            best(&timings.follow),
            best(&timings.expand),
            best(&timings.runner),
        );
    }
}
