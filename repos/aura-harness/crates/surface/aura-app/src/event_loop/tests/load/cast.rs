//! Who takes part in a load run: the channel's members, the user who
//! switches between them, and the driver that gives the local members
//! their work.

use super::super::*;
use crate::event_loop::inbox::{assign, AssignArgs};
use aura_store_db::NewChannel;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// How often each local member is given new work.
pub(super) const TURN_EVERY: Duration = Duration::from_secs(2);
/// How often the user switches agents.
const SWITCH_EVERY: Duration = Duration::from_secs(1);
/// How often a probe goes to the loop.
const PROBE_EVERY: Duration = Duration::from_millis(50);

/// The agents of one run.
pub(super) struct Cast {
    pub(super) coordinator: AgentId,
    pub(super) channel: String,
    pub(super) local: Vec<(AgentId, String)>,
    pub(super) cloud: Vec<AgentId>,
}

/// A channel with `n` members, half of them cloud members, and `n`
/// archived agents.
pub(super) async fn cast(fixture: &Fixture, n: usize) -> Cast {
    named_cast(fixture, n, "load").await
}

pub(super) async fn named_cast(fixture: &Fixture, n: usize, slug: &str) -> Cast {
    let new = NewChannel {
        slug: slug.to_string(),
        title: "Load".to_string(),
        description: "The load harness's channel.".to_string(),
        ..NewChannel::default()
    };
    let channel = channels::create_channel(&fixture.hub, new).await.unwrap();
    let mut cast = Cast {
        coordinator: channel.coordinator,
        channel: channel.id.clone(),
        local: Vec::new(),
        cloud: Vec::new(),
    };
    for at in 0..n {
        let agent = subagents::lock(&fixture.hub.registry)
            .create(Some(format!("Member {at}")))
            .unwrap()
            .agent_id();
        let member = lock_registry_agent(fixture, agent);
        channels::join_parent_channel(&fixture.hub, channel.coordinator, &member).unwrap();
        if at % 2 == 0 {
            cast.local.push((agent, member.code.clone().unwrap()));
        } else {
            cast.cloud.push(agent);
        }
        let old = subagents::lock(&fixture.hub.registry)
            .create(Some(format!("Old {at}")))
            .unwrap()
            .agent_id();
        subagents::lock(&fixture.hub.registry).archive(old).unwrap();
    }
    cast
}

impl Cast {
    /// Everyone the user switches to: cloud and local members by turns,
    /// so a short run shows both, then the coordinator.
    pub(super) fn everyone(&self) -> Vec<AgentId> {
        let local = self.local.iter().map(|(agent, _)| *agent);
        (self.cloud.iter().copied().zip(local))
            .flat_map(|(cloud, local)| [cloud, local])
            .chain([self.coordinator])
            .collect()
    }
}

/// What the user does besides typing: switch agents and probe the loop.
/// It runs beside the UI, at the UI's priority, as the UI sends what the
/// user does.
pub(super) struct User {
    pub(super) hub: Arc<AgentHub>,
    pub(super) events: mpsc::Sender<UiEvent>,
    pub(super) everyone: Vec<AgentId>,
    pub(super) stop: Arc<AtomicBool>,
}

impl User {
    /// Probe the loop every [`PROBE_EVERY`] and switch agents every
    /// [`SWITCH_EVERY`] until `stop`.
    pub(super) fn run(self) {
        let started = Instant::now();
        let mut next_switch = started;
        let (mut probes, mut switch) = (0u32, 0usize);
        while !self.stop.load(Ordering::Relaxed) {
            probes += 1;
            std::thread::sleep(
                (started + PROBE_EVERY * probes).saturating_duration_since(Instant::now()),
            );
            self.hub.loop_work.timings.probe_sent();
            let _ = self.events.blocking_send(UiEvent::ShowHelp);
            if Instant::now() >= next_switch {
                next_switch += SWITCH_EVERY;
                switch += 1;
                let agent = self.everyone[switch % self.everyone.len()];
                let _ = self
                    .events
                    .blocking_send(UiEvent::SelectAgent(agent.to_hex()));
            }
        }
    }
}

/// What gives the local members their work.
pub(super) struct Driver {
    pub(super) hub: Arc<AgentHub>,
    pub(super) cast: Cast,
    pub(super) stop: Arc<AtomicBool>,
}

impl Driver {
    /// Assign each local member work every [`TURN_EVERY`], spread over
    /// the period, until `stop`.
    pub(super) async fn run(self) {
        let started = Instant::now();
        let spread = TURN_EVERY / u32::try_from(self.cast.local.len().max(1)).unwrap_or(1);
        let mut next_turn: Vec<Instant> = (0..self.cast.local.len())
            .map(|at| started + spread * u32::try_from(at).unwrap_or(0))
            .collect();
        while !self.stop.load(Ordering::Relaxed) {
            let Some((at, due)) = next_turn
                .iter()
                .copied()
                .enumerate()
                .min_by_key(|(_, due)| *due)
            else {
                return;
            };
            tokio::time::sleep_until(due.into()).await;
            next_turn[at] += TURN_EVERY;
            self.assign(&self.cast.local[at].1, started.elapsed()).await;
        }
    }

    async fn assign(&self, code: &str, at: Duration) {
        let args = AssignArgs {
            attachments: None,
            to: Some(code.to_lowercase()),
            agent: None,
            subject: format!("Task at {}", at.as_millis()),
            prompt: "Read the footer and say what it links to.".to_string(),
            todo_id: None,
            withdraw: false,
            fresh: None,
            placement: None,
            delivery: None,
            plan_only: false,
        };
        let _ = assign(&self.hub, self.cast.coordinator, args).await;
    }
}
