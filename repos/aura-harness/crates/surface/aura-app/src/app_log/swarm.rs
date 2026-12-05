//! The swarm journal, `AURA_HOME/logs/swarm.jsonl`: a JSON record a line
//! for what the swarm did — each agent's turns, the notices and inbox
//! messages between agents and coordinators, the merge queues' entries
//! and runners — and once a minute a `heartbeat` of where everything
//! stands, so a night's run reads back as one timeline. `aura.log` keeps
//! the detail; this keeps the shape. `docs/swarm-journal.md` describes
//! the records.
//!
//! # Invariants
//!
//! - Writing never blocks on anything but the file, never goes through
//!   `tracing` (whose stderr may be stuck) and never fails the app: the
//!   watchdog ([`super::watchdog`]) writes here while the rest is stuck.
//! - It never grows past [`super::journal::MAX_BYTES`] times [`KEEP`]
//!   plus one, and every line is masked first.
//! - Text fields are cut to [`TEXT_CHARS`]: a record says what happened,
//!   the log and the chats say the rest.

use super::journal::Journal;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Rotated journals kept beside the current one.
pub(crate) const KEEP: usize = 9;

/// Longest a text field of a record gets.
pub(crate) const TEXT_CHARS: usize = 240;

/// The journal of this run, once [`open`]ed.
static SWARM: OnceLock<Journal> = OnceLock::new();

/// When each agent's turn under way started.
static TURNS: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();

/// The event loop's event under way and its work since the last heartbeat.
static LOOP: Mutex<LoopNow> = Mutex::new(LoopNow {
    in_flight: None,
    last_end: None,
    window: LoopWindow {
        events: 0,
        busy: Duration::ZERO,
        slowest: None,
    },
});

struct LoopNow {
    in_flight: Option<(&'static str, Instant)>,
    last_end: Option<Instant>,
    window: LoopWindow,
}

/// What the event loop did over one heartbeat's window.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct LoopWindow {
    /// Events it handled
    pub(crate) events: u64,
    /// Time it spent on them
    pub(crate) busy: Duration,
    /// The longest one, and its kind
    pub(crate) slowest: Option<(&'static str, Duration)>,
}

/// Write swarm records to the journal in `home`, the resolved
/// `AURA_HOME`, from now on, starting with an `app_start` record.
pub(crate) fn open(home: &Path) {
    if let Ok(journal) = Journal::open_keeping(journal_path(home), KEEP) {
        if SWARM.set(journal).is_ok() {
            record(
                "app_start",
                serde_json::json!({
                    "pid": std::process::id(),
                    "version": env!("CARGO_PKG_VERSION"),
                    "launched_at": super::journal::launched_at(),
                }),
            );
        }
    }
}

/// The swarm journal's path in `home`, the resolved `AURA_HOME`.
pub(crate) fn journal_path(home: &Path) -> std::path::PathBuf {
    aura_config::app_log_path(home).with_file_name("swarm.jsonl")
}

/// Append one record to the journal in `home` from a process that runs
/// no app: the desktop's supervisor, between the apps it starts.
pub fn record_in(home: &Path, event: &str, fields: Value) {
    if let Ok(journal) = Journal::open_keeping(journal_path(home), KEEP) {
        journal.append(&line(event, fields));
    }
}

/// Append one record: `event` and `fields` (an object; anything else is
/// kept under `value`), after the time it was written.
pub(crate) fn record(event: &str, fields: Value) {
    let Some(journal) = SWARM.get() else {
        return;
    };
    journal.append(&line(event, fields));
}

/// The line [`record`] writes: `at` and `event` first, then `fields`.
pub(super) fn line(event: &str, fields: Value) -> String {
    let fields = match fields {
        Value::Object(map) => map,
        Value::Null => Map::new(),
        other => Map::from_iter([("value".to_string(), other)]),
    };
    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut out = format!(
        "{{\"at\":{},\"event\":{}",
        Value::from(at),
        Value::from(event)
    );
    for (key, value) in fields {
        out.push(',');
        out.push_str(&Value::from(key).to_string());
        out.push(':');
        out.push_str(&value.to_string());
    }
    out.push('}');
    out
}

/// `text` cut to [`TEXT_CHARS`], on one line.
pub(crate) fn text(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.trim();
    match flat.char_indices().nth(TEXT_CHARS) {
        Some((cut, _)) => format!("{}…", &flat[..cut]),
        None => flat.to_string(),
    }
}

fn turns() -> std::sync::MutexGuard<'static, HashMap<String, Instant>> {
    TURNS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// A turn of `agent` (hex id) started: a `turn_start` record, and its
/// start kept for the `turn_end` record's `ran_s`.
pub(crate) fn turn_started(agent: &str, mut fields: Value) {
    turns().insert(agent.to_string(), Instant::now());
    if let Value::Object(map) = &mut fields {
        map.insert("agent".to_string(), Value::from(agent));
    }
    record("turn_start", fields);
}

/// A turn of `agent` ended: a `turn_end` record with how long it ran,
/// when its start was heard in this run.
pub(crate) fn turn_ended(agent: &str, mut fields: Value) {
    let started = turns().remove(agent);
    if let Value::Object(map) = &mut fields {
        map.insert("agent".to_string(), Value::from(agent));
        if let Some(started) = started {
            map.insert(
                "ran_s".to_string(),
                Value::from(started.elapsed().as_secs()),
            );
        }
    }
    record("turn_end", fields);
}

/// How long `agent`'s turn under way has run, when one is.
pub(crate) fn turn_running(agent: &str) -> Option<Duration> {
    turns().get(agent).map(Instant::elapsed)
}

fn loop_now() -> std::sync::MutexGuard<'static, LoopNow> {
    LOOP.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The event under way and for how long; how long ago one last ended.
type LoopState = (Option<(&'static str, Duration)>, Option<Duration>);

impl LoopNow {
    fn began(&mut self, kind: &'static str) {
        self.in_flight = Some((kind, Instant::now()));
    }

    fn ended(&mut self, kind: &'static str, took: Duration) {
        self.in_flight = None;
        self.last_end = Some(Instant::now());
        let window = &mut self.window;
        window.events += 1;
        window.busy += took;
        if window.slowest.is_none_or(|(_, slowest)| took > slowest) {
            window.slowest = Some((kind, took));
        }
    }

    fn state(&self) -> LoopState {
        (
            self.in_flight.map(|(kind, since)| (kind, since.elapsed())),
            self.last_end.map(|at| at.elapsed()),
        )
    }
}

/// The event loop takes an event of `kind` now.
pub(crate) fn loop_began(kind: &'static str) {
    loop_now().began(kind);
}

/// The event loop spent `took` on an event of `kind`.
pub(crate) fn loop_ended(kind: &'static str, took: Duration) {
    loop_now().ended(kind, took);
}

/// The event loop's event under way, and for how long; and how long ago
/// it last finished one.
pub(crate) fn loop_state() -> LoopState {
    loop_now().state()
}

/// What the loop did since the last call, and a new window begun.
pub(crate) fn take_loop_window() -> LoopWindow {
    std::mem::take(&mut loop_now().window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_starts_with_its_time_and_event_and_keeps_the_fields() {
        let line = line("turn_end", serde_json::json!({"agent": "ab", "ran_s": 3}));
        let value: Value = serde_json::from_str(&line).unwrap();
        assert!(line.starts_with("{\"at\":\""), "{line}");
        assert_eq!(value["event"], "turn_end");
        assert_eq!(value["agent"], "ab");
        assert_eq!(value["ran_s"], 3);
        let bare: Value = serde_json::from_str(&super::line("tick", Value::Null)).unwrap();
        assert_eq!(bare["event"], "tick");
    }

    #[test]
    fn text_is_one_line_and_cut() {
        assert_eq!(text("  a\nb\tc "), "a b c");
        let long = "x".repeat(TEXT_CHARS + 10);
        let cut = text(&long);
        assert_eq!(cut.chars().count(), TEXT_CHARS + 1);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn a_turn_end_says_how_long_the_turn_ran() {
        turn_started("t-1", serde_json::json!({}));
        assert!(turn_running("t-1").is_some());
        turn_ended("t-1", serde_json::json!({"outcome": "done"}));
        assert!(turn_running("t-1").is_none());
    }

    #[test]
    fn the_loop_window_keeps_its_slowest_event() {
        let mut now = LoopNow {
            in_flight: None,
            last_end: None,
            window: LoopWindow::default(),
        };
        now.began("sweep");
        assert_eq!(now.state().0.map(|(kind, _)| kind), Some("sweep"));
        now.ended("sweep", Duration::from_millis(900));
        now.ended("ui", Duration::from_millis(5));
        let (in_flight, last_end) = now.state();
        assert!(in_flight.is_none() && last_end.is_some());
        assert_eq!(now.window.events, 2);
        assert_eq!(
            now.window.slowest,
            Some(("sweep", Duration::from_millis(900)))
        );
    }
}
