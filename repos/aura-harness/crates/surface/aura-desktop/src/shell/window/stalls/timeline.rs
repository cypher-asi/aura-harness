use super::host::{Host, Sampler};
use super::pressure::{Advice, Observer};
use super::{mpsc, Duration, Instant, Interval, Mutex};
use std::collections::VecDeque;
use std::io::Write;
use std::path::Path;

const ACTIVE: Duration = Duration::from_secs(2);
const IDLE: Duration = Duration::from_secs(15);
const HISTORY: Duration = Duration::from_secs(120);
const LIMIT: usize = 62;

#[derive(Clone, Copy)]
struct Row {
    at: Duration,
    ui: Interval,
    host: Host,
    advice: Advice,
}

#[derive(Default)]
struct Timeline {
    recent: VecDeque<Row>,
    frozen: VecDeque<Vec<Row>>,
    until: Option<Duration>,
    manual: bool,
    observer: Observer,
}

impl Timeline {
    fn add(&mut self, mut row: Row, marker: bool) -> bool {
        let at = row.at;
        row.advice = self.observer.observe(at, row.ui, row.host);
        let s = row.ui;
        let stall = [
            s.input_ack_us,
            s.dispatch_us,
            s.late_us,
            s.drain_us,
            s.paint_us,
            s.render_us,
            s.show_us,
        ]
        .into_iter()
        .max()
        .is_some_and(|t| t > 100_000);
        while self.recent.len() >= LIMIT || self.recent.front().is_some_and(|r| at - r.at > HISTORY)
        {
            self.recent.pop_front();
        }
        self.recent.push_back(row);
        self.manual |= marker;
        if stall || marker {
            self.until = Some(at + IDLE);
        }
        if self.until.is_none_or(|end| at < end) {
            return false;
        }
        self.until = None;
        if self.frozen.len() == 3 {
            self.frozen.pop_front();
        }
        self.frozen.push_back(self.recent.iter().copied().collect());
        std::mem::take(&mut self.manual)
    }

    fn export(&self, dir: &Path) -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut out = std::io::BufWriter::new(
            options
                .write(true)
                .create_new(true)
                .open(dir.join("desktop-stalls.txt"))?,
        );
        for capture in &self.frozen {
            writeln!(out, "desktop local; interval maxima; elapsed ms")?;
            for row in capture {
                writeln!(out, "shadow={:?}", row.advice)?;
                let Host {
                    cpu_pct,
                    available_pct,
                    swap_in_pages,
                    io_stall_us,
                    desktop_cpu_ticks,
                    desktop_rss_kib,
                    desktop_read_bytes,
                    desktop_write_bytes,
                } = row.host;
                writeln!(out,"{} {:?} cpu_pct={cpu_pct:?} available_pct={available_pct:?} swap_in_pages={swap_in_pages:?} io_stall_us={io_stall_us:?} desktop_cpu_ticks={desktop_cpu_ticks:?} desktop_rss_kib={desktop_rss_kib:?} desktop_read_bytes={desktop_read_bytes:?} desktop_write_bytes={desktop_write_bytes:?}",row.at.as_millis(),row.ui)?;
            }
        }
        out.flush()
    }
}

fn marker(dir: &Path) -> Option<std::time::SystemTime> {
    dir.join("just-stalled")
        .symlink_metadata()
        .ok()?
        .modified()
        .ok()
}

pub(super) fn record(counters: &Mutex<Interval>, rx: &mpsc::Receiver<()>, dir: &Path) {
    let mut samples = Sampler::default();
    let mut timeline = Timeline::default();
    let mut last = marker(dir);
    let start = Instant::now();
    let mut active = true;
    loop {
        let period = if active
            || timeline.until.is_some()
            || timeline
                .recent
                .back()
                .is_some_and(|r| r.advice != Advice::Static)
        {
            ACTIVE
        } else {
            IDLE
        };
        match rx.recv_timeout(period) {
            Ok(()) => std::thread::sleep(ACTIVE),
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => (),
        }
        let ui = {
            let Ok(mut guard) = counters.lock() else {
                return;
            };
            let snapshot = *guard;
            *guard = Interval {
                hidden: snapshot.hidden,
                gpu: snapshot.gpu,
                ..Interval::default()
            };
            snapshot
        };
        active = ui.commands > 0 || ui.input_ack_us > 0;
        let current = marker(dir);
        let marked = current.is_some() && current != last;
        last = current;
        let row = Row {
            at: start.elapsed(),
            ui,
            host: samples.sample(),
            advice: Advice::Static,
        };
        if timeline.add(row, marked) {
            if let Err(error) = timeline.export(dir) {
                tracing::warn!(%error,"cannot export desktop stall snapshots");
            }
        }
    }
}

#[test]
fn snapshots_are_bounded_redacted_and_never_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let mut timeline = Timeline::default();
    let mut exports = Vec::new();
    for seconds in (0..=600).step_by(2) {
        let ui = Interval {
            late_us: if seconds % 100 == 0 { 101_000 } else { 0 },
            ..Interval::default()
        };
        if timeline.add(
            Row {
                at: Duration::from_secs(seconds),
                ui,
                host: Host::default(),
                advice: Advice::Static,
            },
            seconds == 500,
        ) {
            exports.push(seconds);
        }
    }
    assert_eq!(exports, [516]);
    assert_eq!(timeline.frozen.len(), 3);
    assert!(timeline.frozen.iter().all(|v| v.len() <= LIMIT));
    assert!(std::mem::size_of::<Row>() * LIMIT * 8 < 2 * 1024 * 1024);
    timeline.export(dir.path()).unwrap();
    let data = std::fs::read_to_string(dir.path().join("desktop-stalls.txt")).unwrap();
    assert!(!data.contains(dir.path().to_str().unwrap()));
    assert!(data.contains("late_us: 101000"));
    assert!(timeline.export(dir.path()).is_err());
}
