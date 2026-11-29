//! The frame recorder: each frame's time, what happened before it and
//! what it laid out (the UI's [`FrameNotes`]), the UI thread's time on a
//! CPU and waiting for one while it drew, and the kind of core it ended
//! on. It keeps the slowest frames and every frame over [`SLOW`], sums
//! those up by cause, and keeps the slowest keys with how long each
//! waited before its frame began. `AURA_LOAD_TRACE=<file>` writes every
//! frame to a CSV file; `AURA_LOAD_RECORD=0` turns the recorder off, to
//! see what it costs.

use super::cpus::{CoreKind, ThreadClock};
use aura_ui_terminal::FrameNotes;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::time::Duration;

/// Frames slower than this are kept and counted by cause.
pub(super) const SLOW: Duration = Duration::from_millis(8);
/// The slowest frames and keys kept.
const KEPT: usize = 20;
/// The slowest frames and keys the report lists.
const LISTED: usize = 10;
/// More blocks than this laid out from nothing is a cause of its own.
const MANY_BLOCKS: usize = 50;

/// One frame as recorded.
#[derive(Debug, Clone)]
pub(super) struct Frame {
    /// When it started, from the start of the span
    pub(super) at: Duration,
    pub(super) took: Duration,
    /// Whether the screen was resized since the frame before
    pub(super) resized: bool,
    pub(super) notes: FrameNotes,
    /// The UI thread's time on a CPU and waiting for one while it drew
    pub(super) clock: Option<ThreadClock>,
    /// The CPU it ended on
    pub(super) cpu: Option<usize>,
}

/// Why a slow frame was slow: the first of these that applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Cause {
    /// It would not have been slow but for waiting for a CPU
    WaitedForCpu,
    Switched,
    HistoryArrived,
    Resized,
    ColorsArrived,
    BlockClosed,
    ReplyFinished,
    ManyBlocks,
    /// Waiting on a lock or another thread, more than on a CPU
    Blocked,
    Other,
}

impl Frame {
    /// Why the frame was slow, if it was.
    pub(super) fn cause(&self) -> Option<Cause> {
        if self.took <= SLOW {
            return None;
        }
        let notes = &self.notes;
        let clock = self.clock.unwrap_or_default();
        let blocked = self.took.saturating_sub(clock.ran + clock.waited);
        Some(if self.took.saturating_sub(clock.waited) <= SLOW {
            Cause::WaitedForCpu
        } else if notes.switched {
            Cause::Switched
        } else if notes.history.is_some() {
            Cause::HistoryArrived
        } else if self.resized || notes.layout.reflowed {
            Cause::Resized
        } else if notes.later.colored > 0 {
            Cause::ColorsArrived
        } else if notes.layout.closed > 0 {
            Cause::BlockClosed
        } else if notes.finished > 0 {
            Cause::ReplyFinished
        } else if notes.layout.afresh > MANY_BLOCKS {
            Cause::ManyBlocks
        } else if self.clock.is_some() && blocked > clock.ran {
            Cause::Blocked
        } else {
            Cause::Other
        })
    }

    fn core(&self) -> char {
        self.cpu.map_or('?', |cpu| CoreKind::of(cpu).letter())
    }

    /// What happened before the frame and what it laid out, in words.
    fn described(&self) -> String {
        let notes = &self.notes;
        let layout = &notes.layout;
        let mut out = String::new();
        if self.resized {
            out.push_str("resized; ");
        }
        if notes.switched {
            let _ = write!(out, "switched to {} blocks; ", layout.blocks);
        }
        if let Some(messages) = notes.history {
            let _ = write!(out, "history of {messages}; ");
        }
        if notes.finished > 0 {
            let _ = write!(out, "{} finished; ", notes.finished);
        }
        let later = notes.later;
        if later.handed + later.colored + later.dropped > 0 {
            let _ = write!(
                out,
                "colors {} asked, {} done, {} dropped; ",
                later.handed, later.colored, later.dropped
            );
        }
        let _ = write!(
            out,
            "laid out {} afresh{}, {} on, {} from the start, {} code closed; {} lines, {} plain; {:.1} ms",
            layout.afresh,
            if layout.threads { " on threads" } else { "" },
            layout.continued,
            layout.restarted,
            layout.closed,
            layout.lines,
            layout.plain_lines,
            ms(layout.took)
        );
        out
    }

    /// The frame as a line of [`CSV_HEADER`].
    fn csv(&self) -> String {
        let notes = &self.notes;
        let layout = &notes.layout;
        let clock = self.clock.unwrap_or_default();
        format!(
            "{:.3},{:.3},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{:.3},{:.3},{:.3},{},{}",
            ms(self.at),
            ms(self.took),
            self.cause().map_or(String::new(), |cause| format!("{cause:?}")),
            u8::from(self.resized),
            u8::from(notes.switched),
            notes.history.map_or(String::new(), |messages| messages.to_string()),
            notes.finished,
            notes.later.handed,
            notes.later.colored,
            notes.later.dropped,
            u8::from(layout.reflowed),
            layout.blocks,
            layout.afresh,
            layout.continued,
            layout.restarted,
            layout.closed,
            u8::from(layout.threads),
            layout.lines,
            layout.plain_lines,
            ms(layout.took),
            ms(clock.ran),
            ms(clock.waited),
            self.cpu.map_or(String::new(), |cpu| cpu.to_string()),
            self.core()
        )
    }
}

const CSV_HEADER: &str = "at_ms,took_ms,cause,resized,switched,history,finished,colors_asked,\
    colors_done,colors_dropped,reflowed,blocks,afresh,continued,restarted,closed,threads,lines,\
    plain_lines,layout_ms,ran_ms,waited_ms,cpu,core";

fn ms(took: Duration) -> f64 {
    took.as_secs_f64() * 1000.0
}

/// A key and the frame that showed it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Key {
    /// From the key's arrival to the end of the frame that showed it
    pub(super) shown: Duration,
    /// From its arrival to the start of that frame
    pub(super) waited: Duration,
    /// That frame's own time
    pub(super) frame: Duration,
    /// When it arrived, from the start of the span
    pub(super) at: Duration,
}

/// The frames and keys a run recorded.
#[derive(Default)]
pub(super) struct FrameLog {
    /// The [`KEPT`] slowest frames, slowest first
    slowest: Vec<Frame>,
    /// Every frame over [`SLOW`]
    slow: Vec<Frame>,
    /// The [`KEPT`] slowest keys, slowest first
    keys: Vec<Key>,
    /// Frames recorded
    pub(super) frames: usize,
    /// Of those, the frames the UI thread ended on an efficiency core
    pub(super) on_efficiency: usize,
    /// Where every frame is written, when `AURA_LOAD_TRACE` names a file
    trace: Option<std::io::BufWriter<std::fs::File>>,
}

impl FrameLog {
    /// A log that writes every frame to the file `AURA_LOAD_TRACE` names,
    /// if it names one.
    pub(super) fn from_env() -> Self {
        let trace = std::env::var_os("AURA_LOAD_TRACE").map(|path| {
            let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            writeln!(file, "{CSV_HEADER}").unwrap();
            file
        });
        Self {
            trace,
            ..Self::default()
        }
    }

    pub(super) fn add(&mut self, frame: Frame) {
        self.frames += 1;
        if frame.cpu.map(CoreKind::of) == Some(CoreKind::Efficiency) {
            self.on_efficiency += 1;
        }
        if let Some(trace) = &mut self.trace {
            let _ = writeln!(trace, "{}", frame.csv());
        }
        if frame.took > SLOW {
            self.slow.push(frame.clone());
        }
        keep_slowest(&mut self.slowest, frame, |frame| frame.took);
    }

    pub(super) fn add_key(&mut self, key: Key) {
        keep_slowest(&mut self.keys, key, |key| key.shown);
    }

    /// The share of frames the UI thread ended on an efficiency core, in
    /// percent.
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn efficiency_share(&self) -> f64 {
        if self.frames == 0 {
            return 0.0;
        }
        100.0 * self.on_efficiency as f64 / self.frames as f64
    }
}

/// Put `item` among `kept`, the [`KEPT`] largest by `size`, largest
/// first.
fn keep_slowest<T>(kept: &mut Vec<T>, item: T, size: impl Fn(&T) -> Duration) {
    let at = kept.partition_point(|known| size(known) >= size(&item));
    if at < KEPT {
        kept.insert(at, item);
        kept.truncate(KEPT);
    }
}

/// The recorder's part of the report: the slowest frames, the frames over
/// [`SLOW`] by cause, and the slowest keys.
pub(super) fn report(out: &mut String, log: &FrameLog) {
    if log.frames == 0 {
        return;
    }
    slowest_frames(out, log);
    let mut causes: BTreeMap<Cause, (usize, Duration)> = BTreeMap::new();
    for (frame, cause) in log
        .slow
        .iter()
        .filter_map(|frame| Some((frame, frame.cause()?)))
    {
        let entry = causes.entry(cause).or_default();
        entry.0 += 1;
        entry.1 = entry.1.max(frame.took);
    }
    let _ = writeln!(out, "ui: frames over {} ms by cause", SLOW.as_millis());
    for (cause, (count, longest)) in causes {
        let _ = writeln!(
            out,
            "  {cause:<18} {count:>5}   longest {:.2} ms",
            ms(longest)
        );
    }
    let _ = writeln!(
        out,
        "ui: slowest keys: to frame, waiting for the frame to start, the frame (ms), when (s)"
    );
    for key in log.keys.iter().take(LISTED / 2) {
        let _ = writeln!(
            out,
            "  {:>7.2} {:>7.2} {:>7.2} {:>7.2}",
            ms(key.shown),
            ms(key.waited),
            ms(key.frame),
            key.at.as_secs_f64()
        );
    }
}

/// The slowest frames, with the UI thread's time on a CPU and waiting
/// for one, and what happened before each.
fn slowest_frames(out: &mut String, log: &FrameLog) {
    let _ = writeln!(
        out,
        "ui: slowest frames ({} recorded, {:.0}% ended on an efficiency core)\n  {:>7} {:>7} core {:>7} {:>7}  what happened",
        log.frames,
        log.efficiency_share(),
        "ms",
        "at s",
        "cpu ms",
        "wait ms"
    );
    for frame in log.slowest.iter().take(LISTED) {
        let clock = frame.clock.unwrap_or_default();
        let _ = writeln!(
            out,
            "  {:>7.2} {:>7.2}    {} {:>7.2} {:>7.2}  {}",
            ms(frame.took),
            frame.at.as_secs_f64(),
            frame.core(),
            ms(clock.ran),
            ms(clock.waited),
            frame.described()
        );
    }
}

impl std::fmt::Display for Cause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::WaitedForCpu => "waited for a CPU",
            Self::Switched => "switched",
            Self::HistoryArrived => "history arrived",
            Self::Resized => "resized",
            Self::ColorsArrived => "colors arrived",
            Self::BlockClosed => "block closed",
            Self::ReplyFinished => "reply finished",
            Self::ManyBlocks => "many blocks",
            Self::Blocked => "blocked on threads",
            Self::Other => "other",
        };
        f.pad(name)
    }
}

#[test]
fn the_log_keeps_the_slowest_in_order() {
    let ms = Duration::from_millis;
    let mut kept = Vec::new();
    for took in [
        5, 30, 1, 22, 9, 30, 2, 15, 40, 3, 11, 7, 25, 8, 6, 18, 4, 33, 12, 10, 16, 21,
    ] {
        keep_slowest(&mut kept, ms(took), |took| *took);
    }
    assert_eq!(kept.len(), KEPT);
    assert_eq!(kept[..4], [ms(40), ms(33), ms(30), ms(30)]);
    assert!(kept.windows(2).all(|pair| pair[0] >= pair[1]));
    assert_eq!(kept.last(), Some(&ms(3)), "the two fastest left out");
}

#[test]
fn a_slow_frame_is_put_down_to_the_first_cause_that_applies() {
    let frame = |notes: FrameNotes| Frame {
        at: Duration::ZERO,
        took: Duration::from_millis(12),
        resized: false,
        notes,
        clock: None,
        cpu: None,
    };
    let mut notes = FrameNotes::default();
    assert_eq!(frame(notes.clone()).cause(), Some(Cause::Other));
    notes.finished = 1;
    assert_eq!(frame(notes.clone()).cause(), Some(Cause::ReplyFinished));
    notes.later.colored = 1;
    assert_eq!(frame(notes.clone()).cause(), Some(Cause::ColorsArrived));
    let mut resized = frame(notes.clone());
    resized.resized = true;
    assert_eq!(resized.cause(), Some(Cause::Resized));
    notes.switched = true;
    resized.notes = notes;
    assert_eq!(
        resized.cause(),
        Some(Cause::Switched),
        "a switch lays out afresh"
    );

    let clocked = |ran: u64, waited: u64| Frame {
        clock: Some(ThreadClock {
            ran: Duration::from_millis(ran),
            waited: Duration::from_millis(waited),
        }),
        ..frame(FrameNotes::default())
    };
    assert_eq!(
        clocked(4, 7).cause(),
        Some(Cause::WaitedForCpu),
        "fast but for the wait"
    );
    assert_eq!(clocked(2, 3).cause(), Some(Cause::Blocked));
    assert_eq!(clocked(9, 1).cause(), Some(Cause::Other));
    let fast = Frame {
        took: SLOW,
        ..frame(FrameNotes::default())
    };
    assert_eq!(fast.cause(), None);
}
