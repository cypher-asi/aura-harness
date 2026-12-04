//! The desktop app's supervisor as a programmed agent's instance: what
//! it told this run of the app as it started it (its environment), and
//! what it did lately, from its records in the swarm journal.
//!
//! There is an instance only when a supervisor started this run: the
//! terminal app, and the desktop app with `AURA_SUPERVISE=0`, have none.

use crate::app_log::watchdog::{LAST_END, RESTARTED_AT, RESTARTS, STARTED_AT, SUPERVISED};
use aura_ui::events::InstanceEvent;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::OnceLock;

/// The most of the journal's end read for the supervisor's records.
const TAIL_BYTES: u64 = 256 * 1024;
/// Records its RECENT keeps.
pub(super) const RECENT: usize = 10;

/// What the supervisor told this run of the app as it started it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Supervisor {
    /// Whether a supervisor started it
    pub(crate) on: bool,
    /// How many times it started the app again
    pub(crate) restarts: u32,
    /// How the run before this one ended, and when this one began, in
    /// Unix milliseconds
    pub(crate) last: Option<(String, u64)>,
    /// When the supervisor itself started, in Unix milliseconds
    pub(crate) started_ms: Option<u64>,
}

/// What the environment says of this run's supervisor, read once.
pub(crate) fn seen() -> &'static Supervisor {
    static SEEN: OnceLock<Supervisor> = OnceLock::new();
    SEEN.get_or_init(|| from_env(|name| std::env::var(name).ok()))
}

/// The supervisor `var` (the environment, by name) describes.
pub(crate) fn from_env(var: impl Fn(&str) -> Option<String>) -> Supervisor {
    Supervisor {
        on: var(SUPERVISED).is_some(),
        restarts: var(RESTARTS).and_then(|n| n.parse().ok()).unwrap_or(0),
        last: var(LAST_END).zip(var(RESTARTED_AT).and_then(|at| at.parse().ok())),
        started_ms: var(STARTED_AT).and_then(|at| at.parse().ok()),
    }
}

/// What the supervisor does now, as its row and instance say it.
pub(crate) fn title(seen: &Supervisor) -> String {
    let Some((how, at_ms)) = &seen.last else {
        return "Watching the app".to_string();
    };
    let at = i64::try_from(*at_ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|at| at.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default();
    let times = match seen.restarts {
        1 => "once".to_string(),
        n => format!("{n} times"),
    };
    format!("Watching; started the app again {times}, last at {at} after it {how}")
}

/// The supervisor's last [`RECENT`] records in the journal at `path`,
/// read from its end; none when it can't be read.
pub(crate) fn read_recent(path: &Path) -> Vec<InstanceEvent> {
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let length = file.metadata().map_or(0, |meta| meta.len());
    let from = length.saturating_sub(TAIL_BYTES);
    if file.seek(SeekFrom::Start(from)).is_err() {
        return Vec::new();
    }
    let mut tail = Vec::new();
    if file.take(TAIL_BYTES).read_to_end(&mut tail).is_err() {
        return Vec::new();
    }
    recent_in(&String::from_utf8_lossy(&tail))
}

/// The supervisor's records (`app_restart`, `app_gave_up`) among the
/// journal lines of `text`, the newest [`RECENT`], oldest first. A line
/// cut at the start of a read tail, or not JSON, is skipped.
pub(crate) fn recent_in(text: &str) -> Vec<InstanceEvent> {
    let mut events: Vec<InstanceEvent> = text.lines().filter_map(event_of).collect();
    let extra = events.len().saturating_sub(RECENT);
    events.drain(..extra);
    events
}

/// The event one journal line is, when it is one of the supervisor's.
fn event_of(line: &str) -> Option<InstanceEvent> {
    let record: serde_json::Value = serde_json::from_str(line).ok()?;
    let field = |name: &str| record.get(name).and_then(serde_json::Value::as_str);
    let text = match field("event")? {
        "app_restart" => {
            let how = field("how").unwrap_or("ended");
            let pause = record.get("pause_s").and_then(serde_json::Value::as_u64);
            match pause {
                Some(pause) => format!("Started the app again after it {how}, {pause} s later"),
                None => format!("Started the app again after it {how}"),
            }
        }
        "app_gave_up" => format!(
            "Gave up starting the app: {}",
            field("why").unwrap_or("it ended")
        ),
        _ => return None,
    };
    let at = chrono::DateTime::parse_from_rfc3339(field("at")?).ok()?;
    Some(InstanceEvent {
        at_ms: u64::try_from(at.timestamp_millis()).unwrap_or(0),
        text,
    })
}
