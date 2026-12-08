//! The QUEUE tab's live part (`docs/merge-queue-runner.md`, "Live feed
//! and progress"): each waiting and running entry's steps, with how long
//! each usually takes, its feed and its place in line
//! ([`live_views`]), and each feed event as the tab takes it between
//! whole queues ([`update_of`]).

use aura_exec_merge_queue::estimate::{expected, starts_at};
use aura_exec_merge_queue::{
    run_order, EntryId, Feed, LiveEvent, LiveKind, MergeEntry, MergeStatus, Pulse, QueuePage,
    Stage, Tone,
};
use aura_ui::events::{
    CheckView, FeedLineView, FeedTone, LiveUpdate, MergeLiveView, PulseView, RunningTestView,
    StageView, WaitingView,
};
use chrono::{DateTime, Duration, Utc};
use std::collections::HashMap;

/// Every waiting and running entry of `page` live at `now`, with what
/// `feed` said of it, in the order IN FLIGHT lists them: the running
/// ones, then the line in the order the queue runs it
/// ([`run_order`]), each with its place, then the ones out of the line
/// (parked, or of a branch waiting out its failures). Places and starts
/// come from that one order, as what each entry waits behind does.
pub(crate) fn live_views(page: &QueuePage, feed: &Feed, now: DateTime<Utc>) -> Vec<MergeLiveView> {
    let usual = expected(&page.entries);
    let starts = starts_at(page, &usual, now);
    let (sent, _) = feed.subscribe();
    let line = run_order(page, now);
    let places: HashMap<&EntryId, usize> = (line.iter().enumerate())
        .map(|(at, entry)| (&entry.id, at + 1))
        .collect();
    let running = (page.entries.iter()).filter(|entry| entry.status == MergeStatus::Running);
    let held = (page.entries.iter())
        .filter(|entry| entry.status == MergeStatus::Queued && !places.contains_key(&entry.id));
    running
        .chain(line.iter().copied())
        .chain(held)
        .map(|entry| {
            let mut view = live_view(entry, &usual, &sent);
            view.place = places.get(&entry.id).copied();
            view.starts = starts.get(&entry.id).map(DateTime::timestamp);
            view
        })
        .collect()
}

/// `entry` live: its steps of the run under way, each with its usual
/// time, and what `sent` said of that run.
fn live_view(
    entry: &MergeEntry,
    usual: &HashMap<Stage, Duration>,
    sent: &[LiveEvent],
) -> MergeLiveView {
    let running = entry.status == MergeStatus::Running;
    let since = entry.started_at.filter(|_| running);
    let ours = this_run(&entry.id, since, sent);
    let mut view = MergeLiveView {
        id: entry.id.to_string(),
        running,
        started: entry
            .started_at
            .filter(|_| running)
            .map(|at| at.timestamp()),
        stages: stages(entry, usual, &ours),
        ..MergeLiveView::default()
    };
    if running {
        // A heartbeat says how the run's check does, not that it spoke.
        view.heard = (ours.iter())
            .filter(|event| !matches!(event.kind, LiveKind::Pulse(_)))
            .map(|event| event.at.timestamp())
            .max();
        let mut stage = None;
        for event in ours {
            if let LiveKind::Stage { stage: now, .. } = &event.kind {
                stage = Some(now.label().to_string());
            }
            if let Some(update) = update_of(event) {
                view.apply(in_stage(update, stage.as_ref()));
            }
        }
    }
    view
}

/// `update`, a line of it marked as said in `stage`.
fn in_stage(update: LiveUpdate, stage: Option<&String>) -> LiveUpdate {
    match update {
        LiveUpdate::Line(line) => LiveUpdate::Line(FeedLineView {
            stage: stage.cloned(),
            ..line
        }),
        other => other,
    }
}

/// The events of `id`'s run under way: from its last merge step on, and
/// none from before the run started at `since`. A run whose own events
/// haven't come yet has none, so it never shows an earlier run's lines
/// or reads as quiet since that run's last word.
fn this_run<'a>(
    id: &EntryId,
    since: Option<DateTime<Utc>>,
    sent: &'a [LiveEvent],
) -> Vec<&'a LiveEvent> {
    let ours: Vec<&LiveEvent> = sent
        .iter()
        .filter(|event| &event.id == id)
        .filter(|event| since.is_none_or(|since| event.at >= since))
        .collect();
    let start = ours
        .iter()
        .rposition(|event| {
            matches!(
                event.kind,
                LiveKind::Stage {
                    stage: Stage::Merge,
                    ..
                }
            )
        })
        .unwrap_or(0);
    ours.into_iter().skip(start).collect()
}

/// Every step of `entry`'s run under way, in order: as marked, with what
/// it said it does, and its usual time.
fn stages(
    entry: &MergeEntry,
    usual: &HashMap<Stage, Duration>,
    ours: &[&LiveEvent],
) -> Vec<StageView> {
    let running = entry.status == MergeStatus::Running;
    Stage::ALL
        .iter()
        .map(|stage| {
            let mark = entry
                .stages
                .iter()
                .rev()
                .find(|mark| mark.stage == *stage)
                .filter(|_| running);
            let said = ours.iter().rev().find_map(|event| match &event.kind {
                LiveKind::Stage { stage: at, said } if at == stage => Some(said.clone()),
                _ => None,
            });
            StageView {
                stage: stage.label().to_string(),
                said,
                started: mark.map(|mark| mark.started_at.timestamp()),
                ended: mark.and_then(|mark| mark.ended_at).map(|at| at.timestamp()),
                passed: mark.and_then(|mark| mark.passed),
                usual: usual.get(stage).map(Duration::num_seconds),
            }
        })
        .collect()
}

/// What the tab takes from `event` between whole queues; `None` for a
/// step or an end, which change the queue: the whole queue is sent then.
pub(crate) fn update_of(event: &LiveEvent) -> Option<LiveUpdate> {
    match &event.kind {
        LiveKind::Line { text, tone } => Some(LiveUpdate::Line(FeedLineView {
            at: event.at.timestamp(),
            text: text.clone(),
            tone: tone_of(*tone),
            stage: None,
        })),
        LiveKind::Status { text } => Some(LiveUpdate::Status(text.clone())),
        LiveKind::Tests { done, total } => Some(LiveUpdate::Tests(*done, *total)),
        LiveKind::Pulse(pulse) => Some(LiveUpdate::Pulse(pulse_view(pulse, event.at))),
        LiveKind::Stage { .. } | LiveKind::Ended { .. } => None,
    }
}

/// `pulse`, sent `at`, as the tab takes it.
fn pulse_view(pulse: &Pulse, at: DateTime<Utc>) -> PulseView {
    PulseView {
        at: at.timestamp(),
        every: i64::from(pulse.every_secs),
        check: pulse.check.as_ref().map(|check| CheckView {
            command: check.command.clone(),
            running: check.running.clone(),
            alive: check.alive,
            processes: check.processes,
            cpu_secs: check.cpu_secs,
            idle_secs: check.idle_secs,
            compiled: check.compiled,
            tests_finished: check.tests_finished,
            tests_running: (check.tests_running.iter())
                .map(|test| RunningTestView {
                    name: test.name.clone(),
                    secs: test.secs,
                })
                .collect(),
        }),
        waiting: pulse.waiting.as_ref().map(|waiting| WaitingView {
            what: waiting.what.clone(),
            since: waiting.since.timestamp(),
        }),
    }
}

const fn tone_of(tone: Tone) -> FeedTone {
    match tone {
        Tone::Plain => FeedTone::Plain,
        Tone::Good => FeedTone::Good,
        Tone::Bad => FeedTone::Bad,
    }
}

#[cfg(test)]
mod tests;
