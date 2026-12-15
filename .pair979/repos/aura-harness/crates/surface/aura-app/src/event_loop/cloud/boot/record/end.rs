//! A boot record written out: its head, which both of a boot's records
//! carry, its end, and the line the app's log sums the boot up in.

use std::collections::BTreeMap;

use serde::Serialize;

use super::{
    app, journal, rfc3339, App, BootRecord, Instant, Ordering, Output, Progress, StageRun,
    SystemTime, WaitRun, Who, ABANDONED, FAILED, IN_FLIGHT, RUNNING, SCHEMA,
};

/// What both of a boot's records say: who booted, why, and when.
#[derive(Serialize)]
pub(super) struct Head<'a> {
    schema: &'static str,
    /// `begin` or `end`
    event: &'static str,
    boot: &'a str,
    kind: &'static str,
    title: &'static str,
    cause: Option<&'a str>,
    #[serde(flatten)]
    who: &'a Who,
    app: &'static App,
    begun_at: &'a str,
    /// Boots under way as it began, itself included
    in_flight: usize,
}

/// What a boot's end record says after its head.
#[derive(Serialize)]
struct Tail<'a> {
    ended_at: String,
    /// How long the boot took, its lead included
    ms: u64,
    /// How long its work ran before its console began
    lead_ms: u64,
    /// `None` for one abandoned
    ok: Option<bool>,
    abandoned: bool,
    /// What its console said as it ended
    summary: &'a str,
    most_in_flight: usize,
    plan: &'a [&'static str],
    stages: &'a [StageRun],
    failed: Option<Failed<'a>>,
    slowest: Option<Timed>,
    waits: &'a [WaitRun],
    waits_dropped: u64,
    waited_ms: u64,
    facts: &'a BTreeMap<String, String>,
    progress: &'a BTreeMap<&'static str, Progress>,
    output: &'a Output,
}

/// A boot's end record.
#[derive(Serialize)]
struct EndRecord<'a> {
    #[serde(flatten)]
    head: Head<'a>,
    #[serde(flatten)]
    tail: Tail<'a>,
}

/// The first stage that failed, and why.
#[derive(Serialize)]
struct Failed<'a> {
    stage: &'static str,
    error: &'a str,
}

/// A stage, and how long it took.
#[derive(Serialize)]
struct Timed {
    stage: &'static str,
    ms: u64,
}

impl BootRecord {
    /// End the boot at `now`, `ok` or not (`None`: abandoned), its
    /// console saying `summary`: write its end record and log how it
    /// went. Only once, and only once it began.
    pub(in crate::event_loop::cloud) fn end_at(
        &mut self,
        ok: Option<bool>,
        summary: &str,
        now: Instant,
    ) {
        if self.ended || self.began.is_none() {
            return;
        }
        self.ended = true;
        IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
        let ms = self.since_begun(now);
        for run in self.stages.iter_mut().filter(|run| run.state == RUNNING) {
            run.ms = Some(ms.saturating_sub(run.at_ms));
        }
        for wait in self.waits.iter_mut().filter(|wait| wait.ms.is_none()) {
            wait.ms = Some(ms.saturating_sub(wait.at_ms));
        }
        journal::write(&EndRecord {
            head: self.head("end"),
            tail: self.tail(ok, summary, ms),
        });
        self.log_end(ok, summary, ms);
    }

    /// What both of the boot's records say, as its `event` record.
    pub(super) fn head(&self, event: &'static str) -> Head<'_> {
        let began = self.began.as_ref();
        Head {
            schema: SCHEMA,
            event,
            boot: &self.boot,
            kind: self.kind.key(),
            title: self.kind.title(),
            cause: self.cause.as_deref(),
            who: &self.who,
            app: app(),
            begun_at: began.map_or("", |began| began.at_wall.as_str()),
            in_flight: began.map_or(0, |began| began.in_flight),
        }
    }

    /// What its end record says after its head, the boot over `ms` in.
    fn tail<'a>(&'a self, ok: Option<bool>, summary: &'a str, ms: u64) -> Tail<'a> {
        Tail {
            ended_at: rfc3339(SystemTime::now()),
            ms,
            lead_ms: self.lead_ms,
            ok,
            abandoned: ok.is_none(),
            summary,
            most_in_flight: self.most_in_flight,
            plan: &self.plan,
            stages: &self.stages,
            failed: self.failed(),
            slowest: self.slowest(),
            waits: &self.waits,
            waits_dropped: self.waits_dropped,
            waited_ms: self.waited_ms(),
            facts: &self.facts,
            progress: &self.progress,
            output: &self.output,
        }
    }

    /// The first stage that failed, and why.
    fn failed(&self) -> Option<Failed<'_>> {
        let run = self.stages.iter().find(|run| run.state == FAILED)?;
        Some(Failed {
            stage: run.stage,
            error: run.detail.as_deref().unwrap_or_default(),
        })
    }

    /// The stage that took longest.
    fn slowest(&self) -> Option<Timed> {
        self.stages
            .iter()
            .filter_map(|run| {
                Some(Timed {
                    stage: run.stage,
                    ms: run.ms?,
                })
            })
            .max_by_key(|timed| timed.ms)
    }

    /// How long the boot's waits took, together.
    fn waited_ms(&self) -> u64 {
        self.waits.iter().filter_map(|wait| wait.ms).sum()
    }

    /// Log how the boot went, over `ms` in, in one line: at warn when it
    /// failed or was abandoned.
    fn log_end(&self, ok: Option<bool>, summary: &str, ms: u64) {
        let stages: Vec<String> = self.stages.iter().map(StageRun::line).collect();
        let stages = stages.join(", ");
        let slowest = self
            .slowest()
            .map(|timed| format!("{} {}ms", timed.stage, timed.ms));
        let longest_wait = self
            .waits
            .iter()
            .max_by_key(|wait| wait.ms)
            .map(WaitRun::line);
        let (waits, waited_ms) = (self.waits.len(), self.waited_ms());
        let fact = |key: &str| self.facts.get(key).map(String::as_str);
        let (machine, snapshot) = (fact("machine"), fact("snapshot"));
        let stages = stages.as_str();
        if ok == Some(true) {
            tracing::info!(
                parent: &self.span,
                ms, stages, slowest, waits, waited_ms, longest_wait, machine, snapshot, summary,
                "boot ended"
            );
            return;
        }
        let failed = self.failed();
        tracing::warn!(
            parent: &self.span,
            abandoned = ok.is_none(),
            ms,
            failed_stage = failed.as_ref().map(|failed| failed.stage),
            error = failed.as_ref().map(|failed| failed.error),
            stages, slowest, waits, waited_ms, longest_wait, machine, snapshot, summary,
            "boot failed"
        );
    }
}

impl Drop for BootRecord {
    fn drop(&mut self) {
        self.end_at(None, ABANDONED, Instant::now());
    }
}
