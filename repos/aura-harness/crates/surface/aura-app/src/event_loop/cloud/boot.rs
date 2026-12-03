use std::future::Future;
use std::pin::Pin;
use std::time::Instant;

use tracing::instrument::Instrumented;
use tracing::Instrument;

use super::*;

mod record;
#[cfg(test)]
mod record_tests;

pub(super) use record::BootKind;
use record::{BootRecord, ChannelNames, ProjectNames, Who};

/// Numbers boot consoles, so each move or wake gets one of its own. Ids
/// also carry when they were made: kept consoles come back after a
/// restart, and must not take a new console's updates.
static NEXT_BOOT: AtomicU64 = AtomicU64::new(1);

/// A boot console in an agent's chat: what a move or a wake shows while
/// it happens. It appears on [`Self::begin`] or with the first event.
///
/// Its id names the boot in the boot journal and in the app's log too:
/// what runs [`Self::within`] it logs in its span, `boot{id kind
/// agent}`, and how it went is written as it begins and ends
/// (`record.rs`).
#[derive(Clone)]
pub(super) struct BootConsoleUi {
    ui: AgentUi,
    id: String,
    kind: BootKind,
    begun: Arc<AtomicBool>,
    /// The agent whose start this console shows, whose rows follow its
    /// steps ([`Self::tracking_start`])
    start: Option<(Arc<AgentHub>, AgentId)>,
    /// Where it reads who it boots ([`Self::about`])
    hub: Option<Arc<AgentHub>>,
    span: tracing::Span,
    record: Arc<Mutex<BootRecord>>,
}

impl BootConsoleUi {
    pub(super) fn new(ui: AgentUi, kind: BootKind) -> Self {
        let id = format!(
            "boot-{}-{}",
            aura_core_types::time::now_ms(),
            NEXT_BOOT.fetch_add(1, Ordering::Relaxed)
        );
        let agent = ui.agent_id();
        let span = tracing::info_span!("boot", id = %id, kind = %kind.key(), agent = %agent);
        let record = BootRecord::new(id.clone(), kind, agent, span.clone());
        Self {
            ui,
            id,
            kind,
            begun: Arc::default(),
            start: None,
            hub: None,
            span,
            record: Arc::new(Mutex::new(record)),
        }
    }

    /// Name in its records who it boots, as `hub` has them: its name,
    /// code and project now, its channel as it begins.
    pub(super) fn about(mut self, hub: &Arc<AgentHub>) -> Self {
        self.record.lock().set_who(who_of(hub, self.ui.agent_id()));
        self.hub = Some(Arc::clone(hub));
        self
    }

    /// Say in its records what started it: `work`, `user`, `retry 2`.
    pub(super) fn cause(self, cause: &str) -> Self {
        self.record.lock().set_cause(cause.to_string());
        self
    }

    /// Run `work` in the boot's span, so what it logs names the boot. On
    /// the heap: a boot's work is a large future, and a debug build copies
    /// one kept inline on the stack each time it moves, past a 2 MiB thread
    /// stack (a test's, a tokio worker's).
    pub(super) fn within<F: Future>(&self, work: F) -> Instrumented<Pin<Box<F>>> {
        Box::pin(work).instrument(self.span.clone())
    }

    /// Also put each step this console shows on `agent`'s rows, as its
    /// start reaches it.
    pub(super) fn tracking_start(self, hub: Arc<AgentHub>, agent: AgentId) -> Self {
        let mut console = self.about(&hub);
        console.start = Some((hub, agent));
        console
    }

    /// Also put each step this console shows on `agent`'s rows under
    /// `title` (`Reconnecting`, `Updating`) until it ends: a turn's wake,
    /// reconnect or node update.
    pub(super) fn tracking_steps(self, hub: Arc<AgentHub>, agent: AgentId, title: &str) -> Self {
        hub.status.track_steps(agent, title);
        self.tracking_start(hub, agent)
    }

    /// Note the plan and the stage `events` reach on the started agent's
    /// rows, and send the rows when that changed them.
    async fn track_steps(&self, events: &[BootEvent]) {
        let Some((hub, agent)) = &self.start else {
            return;
        };
        let mut changed = false;
        for event in events {
            changed |= match event {
                BootEvent::Plan(stages) => hub.status.plan_start(
                    *agent,
                    stages.iter().map(|stage| stage.key().to_string()).collect(),
                ),
                BootEvent::Stage {
                    stage,
                    state: StageState::Started,
                } => hub.status.start_stage(
                    *agent,
                    (stage.key(), stage.label()),
                    aura_core_types::time::now_ms(),
                ),
                BootEvent::Progress { stage, done, total } => {
                    hub.status
                        .step_progress(*agent, stage.key(), (*done, *total))
                }
                _ => false,
            };
        }
        if changed {
            hub.send_agent_list().await;
        }
    }

    async fn send(&self, update: BootUpdate) {
        self.ui
            .send(UiCommand::Boot {
                id: self.id.clone(),
                update,
            })
            .await;
    }

    /// Show the console now.
    pub(super) async fn begin(&self) {
        if !self.begun.swap(true, Ordering::Relaxed) {
            self.record_begin().await;
            self.send(BootUpdate::Begin {
                title: self.kind.title().to_string(),
            })
            .await;
        }
    }

    /// Name its agent's channel in its records, read off the event loop,
    /// then write the first of them.
    async fn record_begin(&self) {
        if let Some(hub) = self.hub.clone() {
            let agent = self.ui.agent_id();
            let read = move || crate::event_loop::inbox::agent_channel(&hub, agent);
            if let Ok(Some(channel)) = tokio::task::spawn_blocking(read).await {
                self.record.lock().set_channel(ChannelNames {
                    id: channel.id,
                    slug: channel.slug,
                    title: channel.title,
                });
            }
        }
        self.record.lock().begin_at(Instant::now());
    }

    pub(super) async fn show(&self, events: Vec<BootEvent>) {
        self.begin().await;
        {
            let now = Instant::now();
            let mut record = self.record.lock();
            for event in &events {
                record.note_at(event, now);
            }
        }
        self.track_steps(&events).await;
        for update in boot_updates(events) {
            self.send(update).await;
        }
    }

    /// Show everything sent on `events` until its reporter is dropped.
    pub(super) fn pump(
        &self,
        mut events: tokio::sync::mpsc::UnboundedReceiver<BootEvent>,
    ) -> tokio::task::JoinHandle<()> {
        let console = self.clone();
        tokio::spawn(async move {
            let mut batch = Vec::new();
            while events.recv_many(&mut batch, 256).await > 0 {
                console.show(std::mem::take(&mut batch)).await;
            }
        })
    }

    /// End the console with `summary`. Returns `false` when it never
    /// showed, so the caller says how it went another way; its records
    /// are written either way.
    pub(super) async fn end(&self, ok: bool, summary: String) -> bool {
        if let Some((hub, agent)) = &self.start {
            if hub.status.end_steps(*agent) {
                hub.send_agent_list().await;
            }
        }
        let shown = self.begun.load(Ordering::Relaxed);
        if !shown {
            self.record_begin().await;
        }
        self.record
            .lock()
            .end_at(Some(ok), &summary, Instant::now());
        if !shown {
            return false;
        }
        self.send(BootUpdate::End { ok, summary }).await;
        true
    }
}

/// Who `agent` is, as `hub`'s registry has them; its channel is read as
/// its boot begins.
fn who_of(hub: &AgentHub, agent: AgentId) -> Who {
    let registry = lock(&hub.registry);
    let entry = registry.find(agent);
    let mut who = Who::agent(agent);
    who.agent.name = entry.map(|entry| entry.display_name().into_owned());
    who.agent.code = entry.and_then(|entry| entry.code.clone());
    who.project = registry.project_of(agent).map(|project| ProjectNames {
        id: project.id.clone(),
        name: project.name(),
    });
    who
}

/// `events` as console updates, runs of log lines sent as one.
pub(super) fn boot_updates(events: Vec<BootEvent>) -> Vec<BootUpdate> {
    let mut updates = Vec::new();
    for event in events {
        let update = match event {
            BootEvent::Plan(stages) => BootUpdate::Plan(
                stages
                    .into_iter()
                    .map(|stage| BootPlanStep {
                        key: stage.key().to_string(),
                        label: stage.label().to_string(),
                    })
                    .collect(),
            ),
            BootEvent::Stage { stage, state } => BootUpdate::Stage {
                key: stage.key().to_string(),
                label: stage.label().to_string(),
                state: match state {
                    StageState::Started => BootStageState::Running,
                    StageState::Done { ms } => BootStageState::Done { ms },
                    StageState::Skipped(reason) => BootStageState::Skipped(reason),
                    StageState::Failed(reason) => BootStageState::Failed(reason),
                },
            },
            BootEvent::Fact { key, value } => BootUpdate::Fact { key, value },
            BootEvent::Log { stderr, line, .. } => {
                let line = BootLogLine { stderr, text: line };
                if let Some(BootUpdate::Log(lines)) = updates.last_mut() {
                    lines.push(line);
                    continue;
                }
                BootUpdate::Log(vec![line])
            }
            BootEvent::Progress { stage, done, total } => BootUpdate::Progress {
                key: stage.key().to_string(),
                done,
                total,
            },
            BootEvent::Waiting { stage, what, limit } => BootUpdate::Waiting {
                key: stage.key().to_string(),
                what,
                limit_ms: limit.map(|limit| u64::try_from(limit.as_millis()).unwrap_or(u64::MAX)),
            },
        };
        updates.push(update);
    }
    updates
}

/// Show `events` on a console of a turn of `agent` titled `title` on its
/// rows, its rows following its steps, as a reconnect or an update does;
/// then end the console when `end`.
#[cfg(test)]
pub(in crate::event_loop) async fn show_turn_events(
    hub: &Arc<AgentHub>,
    agent: AgentId,
    (title, end): (&str, bool),
    events: Vec<BootEvent>,
) {
    let ui = AgentUi::new(hub.commands().clone(), agent);
    let console =
        BootConsoleUi::new(ui, BootKind::Reconnect).tracking_steps(Arc::clone(hub), agent, title);
    console.show(events).await;
    if end {
        console.end(true, "Following its turn".to_string()).await;
    }
}

/// Show `events` on a start console of `agent`, its rows following its
/// steps, as a cloud start does.
#[cfg(test)]
pub(in crate::event_loop) async fn show_start_events(
    hub: &Arc<AgentHub>,
    agent: AgentId,
    events: Vec<BootEvent>,
) {
    let ui = AgentUi::new(hub.commands().clone(), agent);
    BootConsoleUi::new(ui, BootKind::Start)
        .tracking_start(Arc::clone(hub), agent)
        .show(events)
        .await;
}

/// [`show_start_events`], then end the console as a start that failed
/// with `why` does; the console's id, which names the boot in its
/// records.
#[cfg(test)]
pub(in crate::event_loop) async fn fail_start_events(
    hub: &Arc<AgentHub>,
    agent: AgentId,
    events: Vec<BootEvent>,
    why: &str,
) -> String {
    let ui = AgentUi::new(hub.commands().clone(), agent);
    let console = BootConsoleUi::new(ui, BootKind::Start)
        .tracking_start(Arc::clone(hub), agent)
        .cause("work");
    console.show(events).await;
    console.end(false, why.to_string()).await;
    console.id.clone()
}
