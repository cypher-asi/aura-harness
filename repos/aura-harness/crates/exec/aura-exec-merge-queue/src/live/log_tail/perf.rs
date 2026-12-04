//! How long the queue's log follower takes to read a check's log of many
//! lines. Ignored by default; run with
//!
//! ```text
//! cargo test --release -p aura-exec-merge-queue --lib log_tail_perf -- --ignored --nocapture
//! ```
//!
//! `AURA_PERF_LINES` lists the log sizes to try (default `5000,20000`).
//! Each figure is the best of [`RUNS`] fresh reads of the whole log.

#![allow(clippy::unwrap_used)]

use super::*;

const RUNS: usize = 3;

/// Line `n` of a cargo test run: test results, some long, and `Running`
/// lines with long paths; every tenth ends in CRLF.
fn log_line(n: usize) -> String {
    let text = match n % 50 {
        0 => format!(
            "     Running unittests src/lib.rs (/home/boxd/aura-queue/work/target/debug/deps/aura_exec_tools-e12e92ecc2c1808c{n})"
        ),
        7 => format!(
            "test tree::a_combination_failing_at_the_root_lands_the_group_before_the_one_that_breaks_it_{n} ... ok"
        ),
        _ => format!("test module_{}::case_{n} ... ok", n % 37),
    };
    let end = if n % 10 == 3 { "\r\n" } else { "\n" };
    text + end
}

/// The time to read all of `log` from its start.
async fn read_whole(log: &PathBuf) -> Duration {
    let feed = Feed::new();
    let mut reading = Reading::default();
    let start = Instant::now();
    while reading.read_more(log, &feed).await {}
    start.elapsed()
}

#[tokio::test]
#[ignore = "a measurement; run with --release --ignored --nocapture"]
async fn log_tail_perf() {
    let sizes = std::env::var("AURA_PERF_LINES").ok().map_or_else(
        || vec![5000, 20000],
        |v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect(),
    );
    let dir = tempfile::tempdir().unwrap();
    println!("| Lines | Bytes | Read |");
    println!("|------:|------:|-----:|");
    for lines in sizes {
        let log = dir.path().join(format!("check-{lines}.log"));
        let text: String = (0..lines).map(log_line).collect();
        tokio::fs::write(&log, &text).await.unwrap();
        let mut best = Duration::MAX;
        for _ in 0..RUNS {
            best = best.min(read_whole(&log).await);
        }
        let ms = best.as_secs_f64() * 1000.0;
        println!("| {lines} | {} | {ms:.2} ms |", text.len());
    }
}
