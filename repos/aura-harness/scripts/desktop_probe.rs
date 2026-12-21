//! Independent sleep overshoot probe. Run alongside a matched workload:
//! `rustc scripts/desktop_probe.rs -o /tmp/probe && /tmp/probe 60`.
use std::time::{Duration, Instant};

fn main() {
    let seconds = std::env::args()
        .nth(1)
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(60)
        .clamp(1, 3600);
    let interval = Duration::from_millis(20);
    let start = Instant::now();
    let mut samples = Vec::new();
    while start.elapsed() < Duration::from_secs(seconds) {
        let at = Instant::now();
        std::thread::sleep(interval);
        samples.push(at.elapsed().saturating_sub(interval).as_micros());
    }
    samples.sort_unstable();
    let percentile = |p: usize| {
        samples
            .get(p * samples.len() / 100)
            .copied()
            .unwrap_or_default()
    };
    let stalls = samples.iter().filter(|&&s| s > 100_000).count();
    println!("{} samples; overshoot us p50={} p95={} p99={} worst={} stalls>100ms={stalls} in {seconds}s",samples.len(),percentile(50),percentile(95),percentile(99),samples.last().copied().unwrap_or_default());
}
