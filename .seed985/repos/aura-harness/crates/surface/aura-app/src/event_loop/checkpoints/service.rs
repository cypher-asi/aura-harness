//! The checkpoint service: takes members' checkpoints as triggers come
//! (a commit, a turn's end) and on a timer while they work (R1.3), at
//! most [`AT_ONCE`] at a time, and tells the coordinator of files that
//! look like secrets (R1.4).

use super::{checkpoint_member, cloud_of, config_of, place_of, Place};
use crate::event_loop::subagents::{lock, AgentHub};
use aura_core_types::AgentId;
use aura_ui::UiCommand;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::{mpsc, Semaphore};
use tokio_util::sync::CancellationToken;

#[cfg(test)]
mod tests;

/// Most checkpoints taken at once.
const AT_ONCE: usize = 4;
/// How often the timer looks for members due a checkpoint.
const TICK: Duration = Duration::from_secs(60);
/// Ticks between sweeps of what is past its recovery window: a day.
const SWEEP_EVERY_TICKS: u64 = 24 * 60;

/// Why a checkpoint is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Why {
    /// The member committed
    Commit,
    /// A turn of the member ended
    TurnEnd,
    /// The timer: it works, or wasn't checkpointed this run yet
    Timer,
    /// Before a transition that could lose its work
    Transition(super::Transition),
    /// Aura checks a member that says its task is done (R4.3)
    Finished,
    /// Its coordinator asked (`checkpoint_now`)
    Asked,
    /// Its coordinator recovered work into it (`recover_work`)
    Recover,
}

impl Why {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::TurnEnd => "turn end",
            Self::Timer => "timer",
            Self::Transition(transition) => transition.as_str(),
            Self::Finished => "task finished",
            Self::Asked => "asked",
            Self::Recover => "recover",
        }
    }
}

/// Ask for a checkpoint of `member` for `why`, when the service runs and
/// `member`'s work is checkpointed. Coalesced with one under way.
pub(crate) fn trigger(hub: &AgentHub, member: AgentId, why: Why) {
    if place_of(hub, member).is_none() {
        return;
    }
    if let Some(triggers) = lock(&hub.coordinated.checkpoints.triggers).as_ref() {
        let _ = triggers.send((member, why));
    }
}

/// Where the coordinators are told of flagged files: the UI.
static COMMANDS: OnceLock<mpsc::Sender<UiCommand>> = OnceLock::new();

/// Start the service for `hub`, until `quit`.
pub(crate) fn start(
    hub: Arc<AgentHub>,
    commands: mpsc::Sender<UiCommand>,
    quit: CancellationToken,
) {
    let (tx, rx) = mpsc::unbounded_channel();
    *lock(&hub.coordinated.checkpoints.triggers) = Some(tx);
    let _ = COMMANDS.set(commands);
    let service = Arc::new(Service {
        hub,
        limit: Arc::new(Semaphore::new(AT_ONCE)),
        pending: Mutex::new(HashMap::new()),
    });
    let (commits_tx, mut commits) = mpsc::unbounded_channel();
    if super::observe::install(commits_tx) {
        let on_commit = Arc::clone(&service);
        let quit = quit.clone();
        tokio::spawn(async move {
            loop {
                let member = tokio::select! {
                    () = quit.cancelled() => return,
                    member = commits.recv() => member,
                };
                let Some(member) = member else { return };
                if place_of(&on_commit.hub, member).is_some() {
                    on_commit.ask(member, Why::Commit);
                }
            }
        });
    }
    tokio::spawn(Arc::clone(&service).listen(rx, quit.clone()));
    tokio::spawn(service.tick(quit));
}

struct Service {
    hub: Arc<AgentHub>,
    limit: Arc<Semaphore>,
    /// Members with a checkpoint under way, and whether another trigger
    /// came meanwhile
    pending: Mutex<HashMap<AgentId, Option<Why>>>,
}

impl Service {
    async fn listen(
        self: Arc<Self>,
        mut rx: mpsc::UnboundedReceiver<(AgentId, Why)>,
        quit: CancellationToken,
    ) {
        loop {
            let next = tokio::select! {
                () = quit.cancelled() => return,
                next = rx.recv() => next,
            };
            let Some((member, why)) = next else { return };
            self.ask(member, why);
        }
    }

    /// Run a checkpoint of `member` unless one is under way, which then
    /// runs once more.
    fn ask(self: &Arc<Self>, member: AgentId, why: Why) {
        {
            let mut pending = lock(&self.pending);
            if let Some(again) = pending.get_mut(&member) {
                *again = Some(why);
                return;
            }
            pending.insert(member, None);
        }
        let service = Arc::clone(self);
        tokio::spawn(async move {
            let mut why = why;
            loop {
                if let Ok(_permit) = Arc::clone(&service.limit).acquire_owned().await {
                    checkpoint_member(&service.hub, member, why, false).await;
                }
                let mut pending = lock(&service.pending);
                match pending.get_mut(&member).and_then(Option::take) {
                    Some(again) => why = again,
                    None => {
                        pending.remove(&member);
                        return;
                    }
                }
            }
        });
    }

    async fn tick(self: Arc<Self>, quit: CancellationToken) {
        let mut seen: HashSet<AgentId> = HashSet::new();
        let mut ticks: u64 = 0;
        loop {
            tokio::select! {
                () = quit.cancelled() => return,
                () = tokio::time::sleep(TICK) => {}
            }
            if ticks.is_multiple_of(SWEEP_EVERY_TICKS) {
                // Once a day: what is past its recovery window goes (R5.1, R7.1).
                crate::event_loop::agents::release_archived(&self.hub).await;
                super::cleanup::sweep_archived(&self.hub).await;
            }
            ticks += 1;
            self.collect_sleep_checkpoints().await;
            let now = aura_core_types::time::now_ms();
            for member in self.due(now, &mut seen) {
                self.ask(member, Why::Timer);
            }
        }
    }

    /// The members due a checkpoint at `now`: those working whose last
    /// try is an interval old, and those not tried this run (`seen`).
    fn due(&self, now: u64, seen: &mut HashSet<AgentId>) -> Vec<AgentId> {
        let members: Vec<AgentId> = lock(&self.hub.channel_members).iter().copied().collect();
        let mut due = Vec::new();
        for member in members {
            if place_of(&self.hub, member).is_none() {
                continue;
            }
            let first = seen.insert(member);
            let interval = config_of(&self.hub, member)
                .interval_minutes
                .saturating_mul(60_000);
            let tried = self
                .hub
                .coordinated
                .checkpoints
                .book
                .entry(member)
                .map(|e| e.tried_at);
            let late = tried.is_none_or(|at| now.saturating_sub(at) >= interval);
            if first || (is_working(&self.hub, member) && late) {
                due.push(member);
            }
        }
        due
    }

    /// Name the cloud members to checkpoint before their machines sleep,
    /// and take what came of those checkpoints into the book.
    async fn collect_sleep_checkpoints(&self) {
        let Some(cloud) = cloud_of(&self.hub) else {
            return;
        };
        // `place_of` takes the members lock too. Drop the guard before
        // inspecting placement, so a tick cannot lock out channel traffic.
        let members: Vec<AgentId> = lock(&self.hub.channel_members).iter().copied().collect();
        let members = members
            .into_iter()
            .filter(|&member| matches!(place_of(&self.hub, member), Some(Place::Cloud(_))))
            .collect();
        cloud.set_checkpoint_members(members);
        let now = aura_core_types::time::now_ms();
        for (member, result) in cloud.take_sleep_checkpoints() {
            let config = config_of(&self.hub, member);
            let flagged = self
                .hub
                .coordinated
                .checkpoints
                .book
                .record(member, &result, now, config);
            if !flagged.is_empty() {
                tell_flagged(&self.hub, member, &flagged).await;
            }
        }
    }
}

/// Whether `member` has a turn under way, here or on its machine.
pub(crate) fn is_working(hub: &AgentHub, member: AgentId) -> bool {
    hub.is_working(member)
}

/// Tell `member`'s coordinator, in its channel, of files its checkpoint
/// stored that look like they hold a secret.
pub(crate) async fn tell_flagged(hub: &AgentHub, member: AgentId, flagged: &[String]) {
    tracing::warn!(member = %member.to_hex(), files = ?flagged, "A checkpoint holds files that look like secrets");
    let Some((channel, coordinator, _)) = crate::event_loop::inbox::member_channel(hub, member)
    else {
        return;
    };
    let Some(commands) = COMMANDS.get().cloned() else {
        return;
    };
    let text = format!(
        "My checkpoint stored {} that look like they hold a secret: {}. It is saved on the \
         remote under refs/aura/wip, not shipped; remove the secret before shipping.",
        if flagged.len() == 1 {
            "a file"
        } else {
            "files"
        },
        flagged.join(", ")
    );
    crate::event_loop::channels::post_note(
        hub,
        &commands,
        &channel,
        (member, vec![coordinator]),
        text,
    )
    .await;
}
