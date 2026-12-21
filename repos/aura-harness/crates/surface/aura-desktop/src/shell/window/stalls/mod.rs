//! Optional desktop flight recorder. Only scalar counters cross the thread
//! boundary. The window never waits for a sample, a file or a free buffer.
mod host;
mod pressure;
mod timeline;

use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy, Debug)]
struct Interval {
    dispatch_us: u64,
    input_ack_us: u64,
    drain_us: u64,
    render_us: u64,
    paint_us: u64,
    show_us: u64,
    late_us: u64,
    frames: u64,
    commands: usize,
    backlog: usize,
    hidden: bool,
    gpu: bool,
}

fn micros(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

struct Shared {
    counters: Arc<Mutex<Interval>>,
    notify: mpsc::SyncSender<()>,
}

#[derive(Default)]
pub(super) struct Recorder {
    shared: Option<Shared>,
    input: Option<Instant>,
    submitted: Option<Instant>,
    deadline: Option<Instant>,
}

impl Recorder {
    pub(super) fn start() -> Self {
        let mut recorder = Self::default();
        let Some(dir) = std::env::var_os("AURA_DESKTOP_STALL_DIR") else {
            return recorder;
        };
        let dir = std::path::PathBuf::from(dir);
        if !dir.is_absolute() {
            tracing::warn!("stall directory must be absolute");
            return recorder;
        }
        let (notify, rx) = mpsc::sync_channel(1);
        let counters = Arc::new(Mutex::new(Interval::default()));
        let worker = counters.clone();
        match std::thread::Builder::new()
            .name("desktop-stalls".into())
            .spawn(move || timeline::record(&worker, &rx, &dir))
        {
            Ok(_) => recorder.shared = Some(Shared { counters, notify }),
            Err(error) => tracing::warn!(%error,"cannot start desktop stall recorder"),
        }
        recorder
    }

    fn update(&self, active: bool, f: impl FnOnce(&mut Interval)) {
        if let Some(shared) = &self.shared {
            if let Ok(mut counters) = shared.counters.try_lock() {
                f(&mut counters);
            }
            if active {
                let _ = shared.notify.try_send(());
            }
        }
    }

    pub(super) fn dispatch(&mut self, start: Instant, dirty: bool) {
        if dirty {
            self.input.get_or_insert(start);
        }
        self.update(true, |s| {
            s.dispatch_us = s.dispatch_us.max(micros(start.elapsed()));
        });
    }

    pub(super) fn drain(&self, elapsed: Duration, commands: usize, backlog: usize) {
        self.update(commands != 0, |s| {
            s.drain_us = s.drain_us.max(micros(elapsed));
            s.commands += commands;
            s.backlog = s.backlog.max(backlog);
        });
    }

    pub(super) fn sleep(&mut self, deadline: Instant) {
        self.deadline = Some(deadline);
    }

    pub(super) fn wake(&mut self) {
        if let Some(due) = self.deadline.take() {
            let late = due.elapsed();
            // Long gaps can be sleep/resume rather than scheduler delay.
            if late < Duration::from_secs(10) {
                self.update(late > Duration::from_millis(100), |s| {
                    s.late_us = s.late_us.max(micros(late));
                });
            }
        }
    }

    pub(super) fn visibility(&mut self, hidden: bool) {
        self.input = None;
        self.submitted = None;
        self.update(false, |s| s.hidden = hidden);
    }

    pub(super) fn frame(&mut self, times: (Duration, Duration), gpu: bool, sent: bool) {
        let input = self.input.take();
        if sent {
            self.submitted = input;
        }
        self.update(input.is_some(), |s| {
            s.render_us = s.render_us.max(micros(times.0));
            s.paint_us = s.paint_us.max(micros(times.1));
            s.gpu = gpu;
        });
    }

    pub(super) fn shown(&mut self, took: Duration) {
        let input = self.submitted.take();
        self.update(input.is_some(), |s| {
            s.frames += 1;
            s.show_us = s.show_us.max(micros(took));
            if let Some(at) = input {
                s.input_ack_us = s.input_ack_us.max(micros(at.elapsed()));
            }
        });
    }
}
