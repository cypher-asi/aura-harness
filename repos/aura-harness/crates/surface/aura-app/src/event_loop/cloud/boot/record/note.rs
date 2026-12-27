//! A boot record taking in who booted and what its console was shown.

use super::{
    journal, ms_of, rfc3339, AgentId, Began, BootEvent, BootKind, BootRecord, ChannelNames,
    Duration, Instant, Ordering, Output, Progress, StageRun, StageState, SystemTime, WaitRun, Who,
    DONE, FAILED, IN_FLIGHT, MAX_WAITS, RUNNING, SKIPPED,
};

impl BootRecord {
    /// The record of console `boot`, a `kind` boot of `agent`, logged in
    /// `span`.
    pub(in crate::event_loop::cloud) fn new(
        boot: String,
        kind: BootKind,
        agent: AgentId,
        span: tracing::Span,
    ) -> Self {
        Self {
            boot,
            kind,
            cause: None,
            who: Who::agent(agent),
            span,
            began: None,
            lead_ms: 0,
            ended: false,
            most_in_flight: 0,
            plan: Vec::new(),
            stages: Vec::new(),
            waits: Vec::new(),
            waits_dropped: 0,
            dropping: Vec::new(),
            facts: std::collections::BTreeMap::new(),
            progress: std::collections::BTreeMap::new(),
            output: Output::default(),
        }
    }

    /// Say what started the boot (`work`, `user`, `retry 2`).
    pub(in crate::event_loop::cloud) fn set_cause(&mut self, cause: String) {
        self.cause = Some(cause);
    }

    /// Name who the boot is for, keeping the channel already known.
    pub(in crate::event_loop::cloud) fn set_who(&mut self, who: Who) {
        let channel = who.channel.or_else(|| self.who.channel.take());
        self.who = Who { channel, ..who };
    }

    /// Name the channel of the agent the boot is for.
    pub(in crate::event_loop::cloud) fn set_channel(&mut self, channel: ChannelNames) {
        self.who.channel = Some(channel);
    }

    /// Begin the boot at `now`: write its begin record and log who it is
    /// for. Only once.
    pub(in crate::event_loop::cloud) fn begin_at(&mut self, now: Instant) {
        if self.began.is_some() {
            return;
        }
        let in_flight = IN_FLIGHT.fetch_add(1, Ordering::Relaxed) + 1;
        self.most_in_flight = in_flight;
        self.began = Some(Began {
            at: now,
            at_wall: rfc3339(SystemTime::now()),
            in_flight,
        });
        journal::write(&self.head("begin"));
        let who = &self.who;
        tracing::info!(
            parent: &self.span,
            name = who.agent.name.as_deref(),
            code = who.agent.code.as_deref(),
            project = who.project.as_ref().map(|project| project.name.as_str()),
            channel = who.channel.as_ref().map(|channel| channel.slug.as_str()),
            cause = self.cause.as_deref(),
            in_flight,
            "boot begun"
        );
    }

    /// Note `event`, shown at `now`.
    pub(in crate::event_loop::cloud) fn note_at(&mut self, event: &BootEvent, now: Instant) {
        let at = self.since_begun(now);
        self.most_in_flight = self.most_in_flight.max(IN_FLIGHT.load(Ordering::Relaxed));
        match event {
            BootEvent::Plan(stages) => self.plan = stages.iter().map(|stage| stage.key()).collect(),
            BootEvent::Stage { stage, state } => self.note_stage(stage.key(), state, at),
            BootEvent::Fact { key, value } => {
                self.facts.insert(key.clone(), value.clone());
            }
            BootEvent::Log {
                stage,
                stderr,
                line,
            } => self.output.note(*stage, *stderr, line),
            BootEvent::Progress { stage, done, total } => {
                let progress = Progress {
                    done: *done,
                    total: *total,
                };
                self.progress.insert(stage.key(), progress);
            }
            BootEvent::Waiting { stage, what, limit } => {
                self.note_wait(stage.key(), what.as_deref(), *limit, at);
            }
        }
    }

    /// Milliseconds from the boot's start (its begin, less its lead) to
    /// `now`; none before it began.
    pub(super) fn since_begun(&self, now: Instant) -> u64 {
        self.began.as_ref().map_or(0, |began| {
            ms_of(now.saturating_duration_since(began.at)) + self.lead_ms
        })
    }

    /// `at`, when a stage that took `ms` ended, with the boot's start
    /// moved back to the stage's when the stage began before it: then no
    /// stage starts before its boot or runs past it.
    fn reach_back(&mut self, at: u64, ms: Option<u64>) -> u64 {
        let Some(extra) = ms
            .and_then(|ms| ms.checked_sub(at))
            .filter(|extra| *extra > 0)
        else {
            return at;
        };
        self.lead_ms += extra;
        for run in &mut self.stages {
            run.at_ms += extra;
        }
        for wait in &mut self.waits {
            wait.at_ms += extra;
        }
        at + extra
    }

    /// Note that `stage` is in `state` now, `at` ms in. A stage begun
    /// again once it ended is a run of its own.
    fn note_stage(&mut self, stage: &'static str, state: &StageState, at: u64) {
        // The widget clears a named wait when its step ends. Keep the
        // journal on the same clock, including callback-driven steps.
        if !matches!(state, StageState::Started) {
            self.note_wait(stage, None, None, at);
        }
        let running = self
            .stages
            .iter()
            .rposition(|run| run.stage == stage && run.state == RUNNING);
        let (state, ms, detail) = match state {
            StageState::Started if running.is_some() => return,
            StageState::Started => (RUNNING, None, None),
            StageState::Done { ms } => (DONE, Some(*ms), None),
            StageState::Skipped(why) => (SKIPPED, None, Some(why.clone())),
            StageState::Failed(why) => {
                let ms = running.map(|run| at.saturating_sub(self.stages[run].at_ms));
                (FAILED, ms, Some(why.clone()))
            }
        };
        let at = self.reach_back(at, ms);
        if let Some(run) = running {
            let run = &mut self.stages[run];
            if let Some(ms) = ms {
                run.at_ms = run.at_ms.min(at.saturating_sub(ms));
            }
            (run.state, run.ms, run.detail) = (state, ms, detail);
            return;
        }
        let at_ms = ms.map_or(at, |ms| at.saturating_sub(ms));
        self.stages.push(StageRun {
            stage,
            at_ms,
            state,
            ms,
            detail,
        });
    }

    /// Note that `stage` waits on `what` now (on nothing, when `None`),
    /// giving up after `limit`, `at` ms in.
    fn note_wait(
        &mut self,
        stage: &'static str,
        what: Option<&str>,
        limit: Option<Duration>,
        at: u64,
    ) {
        let open = self
            .waits
            .iter()
            .rposition(|wait| wait.stage == stage && wait.ms.is_none());
        match (what, open) {
            (None, Some(open)) => {
                let wait = &mut self.waits[open];
                wait.ms = Some(at.saturating_sub(wait.at_ms));
            }
            (None, None) => self.dropping.retain(|dropped| *dropped != stage),
            (Some(what), Some(open)) => self.waits[open].said(what, limit),
            (Some(_), None) if self.dropping.contains(&stage) => {}
            (Some(_), None) if self.waits.len() >= MAX_WAITS => {
                self.waits_dropped += 1;
                self.dropping.push(stage);
            }
            (Some(what), None) => self.waits.push(WaitRun {
                stage,
                what: what.to_string(),
                last: None,
                at_ms: at,
                ms: None,
                limit_ms: limit.map(ms_of),
            }),
        }
    }
}
