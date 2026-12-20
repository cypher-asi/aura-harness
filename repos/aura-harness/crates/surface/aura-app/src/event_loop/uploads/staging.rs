//! Staging a message's attachments off the event loop.
//!
//! A file has no size limit (the user's decision; see
//! `aura_core_types::attachments`), and a message carries a large one by
//! its path. Copying it into the upload store takes as long as the file
//! is big, and the loop must not wait that long: nothing else would be
//! handled meanwhile, and its watchdog counts an event stuck for a minute
//! as a freeze. So a message with a file by its path is staged on a task
//! of its own, and the loop carries on with it when the task reports
//! back ([`arrived`]).
//!
//! # Invariants
//!
//! * One agent has at most one staging in flight. What the user sends it
//!   meanwhile (messages, queue edits) waits behind it, oldest first, so
//!   its messages reach it in the order they were sent and each word of
//!   an upload settles the chat's oldest message still sending.
//! * A message whose attachments are all in memory, to an agent with
//!   nothing in flight, is staged on the loop as it always was.
//! * A staging always reports back, also when its task stopped: the
//!   agent is never left waiting on one that is gone.

use super::super::delivery::deliver_staged;
use super::super::steering::SteerSource;
use super::super::ui_events::edit_queued_staged;
use super::super::LoopState;
use super::{stage, stage_and_tell, store, AgentUi};
use aura_core_types::attachments::AttachmentRef;
use aura_core_types::AgentId;
use aura_ui::events::Attachment;
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};
use tokio::sync::mpsc;
use tracing::info;

/// What to do with a message once its attachments are staged.
#[derive(Debug)]
pub(crate) enum Then {
    /// Give it to its agent
    Deliver {
        /// Who it is from
        source: SteerSource,
        /// Its text
        text: String,
        /// Whether the chat shows it already
        shown: bool,
    },
    /// Make it the queued message `id`
    EditQueued {
        /// The queued message edited
        id: u64,
        /// Its new text
        text: String,
    },
}

impl Then {
    /// Whether it is something the user sent, which keeps its place
    /// behind a staging in flight. A notice or mail has no attachments
    /// and is not held up by the user's file.
    const fn is_the_users(&self) -> bool {
        match self {
            Self::Deliver { source, .. } => matches!(source, SteerSource::User),
            Self::EditQueued { .. } => true,
        }
    }
}

/// A message to stage.
#[derive(Debug)]
pub(crate) struct Job {
    /// Who it is for
    pub(crate) agent: AgentId,
    /// What it carries
    pub(crate) attachments: Vec<Attachment>,
    /// What follows
    pub(crate) then: Then,
}

/// A staging that ended, for the loop.
#[derive(Debug)]
pub(crate) struct Staged {
    agent: AgentId,
    then: Then,
    result: Result<Vec<AttachmentRef>, String>,
}

/// The stagings in flight, what waits behind them and where their ends
/// go.
pub(crate) struct Staging {
    tx: mpsc::UnboundedSender<Staged>,
    taken: Mutex<Option<mpsc::UnboundedReceiver<Staged>>>,
    /// The agents with a staging in flight, each with what waits behind
    /// it, oldest first
    waiting: Mutex<HashMap<AgentId, VecDeque<Job>>>,
}

impl Default for Staging {
    fn default() -> Self {
        let (tx, taken) = mpsc::unbounded_channel();
        Self {
            tx,
            taken: Mutex::new(Some(taken)),
            waiting: Mutex::default(),
        }
    }
}

impl Staging {
    /// The ends of the stagings, for the event loop; `None` once taken.
    pub(crate) fn take(&self) -> Option<mpsc::UnboundedReceiver<Staged>> {
        self.taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    fn waiting(&self) -> std::sync::MutexGuard<'_, HashMap<AgentId, VecDeque<Job>>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `agent` has a staging in flight.
    pub(crate) fn is_busy(&self, agent: AgentId) -> bool {
        self.waiting().contains_key(&agent)
    }

    /// Keep `job` behind the staging in flight for its agent.
    fn hold(&self, job: Job) {
        self.waiting().entry(job.agent).or_default().push_back(job);
    }

    /// The next job waiting for `agent`; with none, the agent has no
    /// staging in flight any more.
    fn next(&self, agent: AgentId) -> Option<Job> {
        let mut waiting = self.waiting();
        let next = waiting.get_mut(&agent).and_then(VecDeque::pop_front);
        if next.is_none() {
            waiting.remove(&agent);
        }
        next
    }
}

/// Whether `job` carries a file by its path, of any size.
fn copies_a_file(job: &Job) -> bool {
    job.attachments.iter().any(|a| a.data.path().is_some())
}

/// Stage `job`'s attachments and carry on with it: on the loop when they
/// are all in memory, else on a task of its own; behind the staging its
/// agent has in flight, when it has one and the job is the user's.
pub(crate) async fn run(state: &mut LoopState<'_>, job: Job) {
    let hub = std::sync::Arc::clone(&state.hub);
    let staging = &hub.loop_work.staging;
    if job.then.is_the_users() && staging.is_busy(job.agent) {
        info!(agent = %job.agent, "A message waits behind the files of an earlier one");
        staging.hold(job);
        return;
    }
    if copies_a_file(&job) {
        start(state, staging, job);
        return;
    }
    stage_now(state, job).await;
}

/// Stage `job`, whose attachments are in memory, here and carry on.
async fn stage_now(state: &mut LoopState<'_>, job: Job) {
    let result = stage(state, job.agent, &job.attachments).await;
    finish(state, job.agent, job.then, result).await;
}

/// Stage `job` on a task of its own; its end reaches the loop as a
/// [`Staged`].
fn start(state: &LoopState<'_>, staging: &Staging, job: Job) {
    staging.waiting().entry(job.agent).or_default();
    let store = store(&state.hub);
    let ui = AgentUi::new(state.commands.clone(), job.agent);
    let back = staging.tx.clone();
    info!(agent = %job.agent, files = job.attachments.len(), "Staging attachments off the event loop");
    tokio::spawn(async move {
        let Job {
            agent,
            attachments,
            then,
        } = job;
        // On a task of its own, so that one that stops still reports.
        let staged =
            tokio::spawn(async move { stage_and_tell(&store, &ui, &attachments).await }).await;
        let result =
            staged.unwrap_or_else(|e| Err(format!("storing the attachments stopped: {e}")));
        // The loop went away: nothing is left to carry on with it.
        let _ = back.send(Staged {
            agent,
            then,
            result,
        });
    });
}

/// A staging ended: carry on with its message, then with what waited
/// behind it, in order, until one of them needs a task of its own.
pub(crate) async fn arrived(state: &mut LoopState<'_>, staged: Staged) {
    let Staged {
        agent,
        then,
        result,
    } = staged;
    finish(state, agent, then, result).await;
    let hub = std::sync::Arc::clone(&state.hub);
    let staging = &hub.loop_work.staging;
    while let Some(job) = staging.next(agent) {
        if copies_a_file(&job) {
            start(state, staging, job);
            return;
        }
        stage_now(state, job).await;
    }
}

/// Carry on with a message whose staging came to `result`.
async fn finish(
    state: &mut LoopState<'_>,
    agent: AgentId,
    then: Then,
    result: Result<Vec<AttachmentRef>, String>,
) {
    match then {
        Then::Deliver {
            source,
            text,
            shown,
        } => deliver_staged(state, agent, (source, text, shown), result).await,
        Then::EditQueued { id, text } => edit_queued_staged(state, agent, id, text, result).await,
    }
}
