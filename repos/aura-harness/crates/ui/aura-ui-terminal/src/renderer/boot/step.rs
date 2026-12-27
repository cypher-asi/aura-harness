//! What a boot console says of its steps beyond their marks: how far an
//! upload has got and how fast, a step taking longer than it should, and
//! which step a quiet console waits on.

use crate::components::{boot_duration as duration, BootConsole, BootStep};
use crate::events::BootStageState;
use crate::host::format_bytes;

/// Steps whose progress is bytes sent, shown as sizes and a speed.
const BYTE_STAGES: &[&str] = &["upload_build"];

/// About how long a step should take at most, ms, by its key; past it the
/// step is said to take longer than usual. Steps not named here get
/// [`USUAL_MS`].
const USUAL_BY_KEY: &[(&str, u64)] = &[
    ("snapshot", 35 * 60_000),
    ("sync_files", 5 * 60_000),
    ("create", 5 * 60_000),
    ("upload_build", 5 * 60_000),
    ("wake", 3 * 60_000),
];

/// How long most steps take at most, ms.
const USUAL_MS: u64 = 90_000;

/// A failed launch should identify the failed step before the machine ID.
pub(super) fn header_detail(console: &BootConsole) -> Option<&str> {
    if console.outcome.as_ref().is_some_and(|outcome| !outcome.ok) {
        if let Some(step) = console
            .steps
            .iter()
            .rev()
            .find(|step| matches!(step.state, BootStageState::Failed(_)))
        {
            return Some(&step.label);
        }
    }
    console.fact("machine")
}

/// The running step's elapsed milliseconds.
fn running_ms(step: &BootStep) -> Option<u64> {
    (step.state == BootStageState::Running)
        .then_some(step.started?)
        .map(|at| u64::try_from(at.elapsed().as_millis()).unwrap_or(u64::MAX))
}

/// Whether `step`, running for `ms`, takes longer than such a step does.
#[must_use]
pub(super) fn is_slow(step: &BootStep, ms: u64) -> bool {
    let usual = USUAL_BY_KEY
        .iter()
        .find(|(key, _)| *key == step.key)
        .map_or(USUAL_MS, |(_, ms)| *ms);
    ms >= usual
}

/// The step the console waits on: the last one running.
pub(super) fn waited_on(console: &BootConsole) -> Option<&BootStep> {
    console
        .steps
        .iter()
        .rev()
        .find(|step| step.state == BootStageState::Running)
}

/// `no news for 15s from Restarting node`: what the header says of a
/// console quiet for `quiet` ms, naming the step it waits on, and that
/// it takes longer than usual when it does.
pub(super) fn quiet_note(console: &BootConsole, quiet: u64) -> Option<String> {
    if !console.is_running() || quiet < super::QUIET_AFTER_MS {
        return None;
    }
    let elapsed = duration(quiet - quiet % 1000);
    match waited_on(console) {
        // A named wait already shows its clock. A long silence still
        // matters, since the clock runs locally even if updates stop.
        Some(step) if step.waiting.is_some() => {
            (quiet >= super::QUIET_WARN_MS).then(|| format!("last update {elapsed} ago"))
        }
        Some(step) => {
            let slow = running_ms(step).is_some_and(|ms| is_slow(step, ms));
            let slow = if slow { ", longer than usual" } else { "" };
            Some(format!("no news for {elapsed} from {}{slow}", step.label))
        }
        None => Some(format!("no news for {elapsed}")),
    }
}

/// How far `step` has got, after its label: `3/9`, or for an upload
/// `42% · 12.3 MiB of 29.0 MiB · 4.1 MiB/s`.
pub(super) fn progress_note(step: &BootStep) -> Option<String> {
    let (done, total) = step.progress.filter(|(_, total)| *total > 0)?;
    if !BYTE_STAGES.contains(&step.key.as_str()) {
        return Some(format!("{done}/{total}"));
    }
    let percent = done.min(total) * 100 / total;
    let mut note = format!(
        "{percent}% · {} of {}",
        format_bytes(done),
        format_bytes(total)
    );
    if let Some(ms) = running_ms(step).filter(|ms| *ms >= 1000 && done > 0) {
        note.push_str(&format!(" · {}/s", format_bytes(done * 1000 / ms)));
    }
    Some(note)
}

/// A running step's time, `1m 05s, longer than usual` once it takes
/// longer than such a step does, and whether it does.
pub(super) fn running_note(step: &BootStep) -> (Option<String>, bool) {
    let Some(ms) = running_ms(step) else {
        return (None, false);
    };
    let slow = is_slow(step, ms);
    let took = duration(ms);
    let note = if slow {
        format!("{took}, longer than usual")
    } else {
        took
    };
    (Some(note), slow)
}
