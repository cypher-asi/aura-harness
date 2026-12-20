//! Handing work and messages to agents: now, into a running turn, or
//! queued until the agent is free.

use super::agent_events::AgentUi;
use super::start_work::start_work;
use super::steering::SteerSource;
use super::turns::{Prompt, Request, Work};
use super::uploads::staging::{Job, Then};
use super::{attachments, cloud, gather, hud, LoopState};
use aura_core_types::attachments::AttachmentRef;
use aura_core_types::AgentId;
use aura_ui::events::Attachment;
use aura_ui::UiCommand;
use tracing::info;

/// Give `text` from `source` to `agent_id`. A harness notice goes into its
/// running turn if it has one that still takes input; a user's message
/// waits in the queue while the agent is busy. Otherwise it runs as a
/// prompt. `shown` is whether the chat already shows it.
pub(super) async fn deliver(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    source: SteerSource,
    text: String,
    shown: bool,
) {
    deliver_with_attachments(state, agent_id, source, text, Vec::new(), shown).await;
}

/// [`deliver`] for a user message with `attachments`. A running turn
/// only takes text, so a message with attachments waits for the next turn.
///
/// The attachments are staged first ([`super::uploads::staging`]): here
/// when they are in memory, as text alone is delivered here; off the
/// loop when one is a file carried by its path, which can be of any
/// size. The message is then given to its agent by [`deliver_staged`],
/// later, and behind it wait the user's next messages to the same agent.
pub(crate) async fn deliver_with_attachments(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    source: SteerSource,
    text: String,
    attachments: Vec<Attachment>,
    shown: bool,
) {
    let job = Job {
        agent: agent_id,
        attachments,
        then: Then::Deliver {
            source,
            text,
            shown,
        },
    };
    super::uploads::staging::run(state, job).await;
}

/// Give `agent_id` the message `(source, text, shown)` whose attachments
/// were staged as `staged`, or say why it was not sent.
pub(super) async fn deliver_staged(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    (source, text, shown): (SteerSource, String, bool),
    staged: Result<Vec<AttachmentRef>, String>,
) {
    let staged = match staged {
        Ok(staged) => staged,
        Err(problem) => {
            let ui = AgentUi::new(state.commands.clone(), agent_id);
            if shown && !state.hub.is_running(agent_id) {
                ui.send(UiCommand::Complete).await;
            }
            ui.send(UiCommand::ShowWarning(format!(
                "Message not sent: {problem}"
            )))
            .await;
            return;
        }
    };
    if source == SteerSource::User {
        state.hub.inbox.set_stopped(agent_id, false);
    }
    if !staged.is_empty() {
        let work = Work::Prompt {
            prompt: Prompt::typed(text, staged),
            shown,
        };
        submit(state, agent_id, work).await;
        return;
    }
    // A user's message waits its turn in the queue, and the user can send
    // it now (`UiEvent::SendQueuedNow`), which puts it into the running
    // turn ([`send_queued_now`]). Harness notices go straight in.
    if source == SteerSource::Harness && steer(state, agent_id, source, &text).await {
        return;
    }
    submit(state, agent_id, prompt_work(source, text, shown)).await;
}

/// Give the harness notice `text` about `topic` to `agent_id`: into its
/// running turn if it has one that still takes input, else as a prompt
/// that waits `urgent` or not ([`super::notices::Notice`]). Returns
/// whether it went into the running turn, where the chat never shows it.
pub(super) async fn deliver_notice(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    text: &str,
    topic: Option<String>,
    urgent: bool,
) -> bool {
    if steer(state, agent_id, SteerSource::Harness, text).await {
        return true;
    }
    let prompt = Prompt {
        topic,
        urgent,
        ..notice_prompt(text)
    };
    let work = Work::Prompt {
        prompt,
        shown: false,
    };
    submit(state, agent_id, work).await;
    false
}

/// Whether `text` from `source` went into `agent_id`'s running turn,
/// which still takes input: one here, or a cloud turn whose node takes
/// input mid-turn ([`cloud::steer`]). The turn adds it to its
/// conversation before its next model call. A user's message also cuts
/// short the command the turn runs ([`interrupt_commands`]), so that call
/// is the next to read it; others wait for the step.
pub(super) async fn steer(
    state: &LoopState<'_>,
    agent_id: AgentId,
    source: SteerSource,
    text: &str,
) -> bool {
    if state.hub.inbox.is_stopped(agent_id) {
        return false;
    }
    let Some(steering) = state.hub.steering(agent_id) else {
        return cloud::steer::steered(state, agent_id, source, text);
    };
    let body = steered_body(state, agent_id, source, text).await;
    let sent = steering.send(source, text.to_string(), body).await;
    if sent {
        info!(%agent_id, ?source, "Sent a message into the running turn");
        if source == SteerSource::User {
            interrupt_commands(agent_id).await;
        }
    }
    sent
}

/// Cut short the foreground commands `agent_id`'s tool calls run, after a
/// message of the user went into its turn: the message is queued first,
/// so the drain after the tool returns takes it. Signalling runs `kill`,
/// so it goes on a blocking thread.
pub(super) async fn interrupt_commands(agent_id: AgentId) {
    let hex = agent_id.to_hex();
    let stopped = tokio::task::spawn_blocking(move || aura_exec_tools::interrupt_commands(&hex))
        .await
        .unwrap_or(0);
    if stopped > 0 {
        info!(%agent_id, stopped, "Cut short running commands for a new message");
    }
}

/// What the model gets for `text` sent into a running turn: a user's
/// message has the files it mentions appended, read from the agent's
/// workspace.
pub(super) async fn steered_body(
    state: &LoopState<'_>,
    agent_id: AgentId,
    source: SteerSource,
    text: &str,
) -> String {
    if source != SteerSource::User || attachments::mentioned_paths(text).is_empty() {
        return text.to_string();
    }
    let Some(kernel) = state.kernel_for(agent_id) else {
        return text.to_string();
    };
    attachments::expand_mentions_in(kernel.agent_workspace(), text.to_string())
        .await
        .text
}

/// A prompt from `source`. Harness notices keep their label so the model
/// can tell them from the user, and carry on with the agent's latest task
/// instead of starting one.
pub(super) fn prompt_work(source: SteerSource, text: String, shown: bool) -> Work {
    match source {
        SteerSource::User => Work::Prompt {
            prompt: Prompt::typed(text, Vec::new()),
            shown,
        },
        SteerSource::Harness => Work::Prompt {
            prompt: notice_prompt(&text),
            shown: false,
        },
        // Inbox mail its turn never took: it carries on the agent's work,
        // ahead of what waits.
        SteerSource::Inbox => Work::Prompt {
            prompt: Prompt {
                urgent: true,
                ..Prompt::inbox(text, Request::Resume)
            },
            shown: false,
        },
    }
}

/// The prompt of the harness notice `text`, labelled as one.
fn notice_prompt(text: &str) -> Prompt {
    Prompt::notice(format!("{}{text}", SteerSource::Harness.prefix()))
}

/// Give `work` to `agent_id`: now if it is idle, else once its current
/// work ends.
pub(super) async fn submit(state: &mut LoopState<'_>, agent_id: AgentId, work: Work) {
    if state.hub.inbox.is_stopped(agent_id) {
        return;
    }
    // A sub-agent given work after its report stays for it.
    state.hub.factory_flows.work_came(agent_id);
    super::agents::bring_back_for_work(state, agent_id).await;
    // A held agent keeps its work queued until the recovery lets it go;
    // user work lets it go now unless cloud access needs an explicit Retry.
    if state.hub.recovery.is_held(agent_id) {
        if is_the_users(&work) && !state.hub.recovery.manual_start_wait(agent_id) {
            super::recover::release(state, agent_id);
        } else {
            info!(%agent_id, "Agent is held for recovery; queueing work");
            state.queued.push_back(agent_id, work);
            hud::send_queued(state, agent_id).await;
            return;
        }
    }
    if gather::holds(state, agent_id, &work) {
        info!(%agent_id, "Gathering the coordinator's messages for one turn; queueing work");
        state.queued.push_back(agent_id, work);
        hud::send_queued(state, agent_id).await;
        return;
    }
    let Some(work) = cloud::submit(state, agent_id, work).await else {
        return;
    };
    if state.hub.is_running(agent_id) {
        info!(%agent_id, "Agent is busy; queueing work");
        state.queued.push_back(agent_id, work);
        hud::send_queued(state, agent_id).await;
        return;
    }
    start_work(state, agent_id, work).await;
}

/// Whether `work` is the user's own: a typed message or command.
fn is_the_users(work: &Work) -> bool {
    match work {
        Work::Prompt { prompt, .. } => prompt.mentions,
        Work::Command { .. } | Work::Compact { .. } | Work::Build { .. } => true,
    }
}

/// Run the oldest queued work of `agent_id` now. A message the user typed
/// goes straight into its running turn when that still takes input
/// ([`steer_front`]): it leaves the queue and shows in the chat at once,
/// and the model reads it before its next call. Other work, or a turn
/// that takes no input, cancels the running turn, and `handle_work_done`
/// then starts the front of the queue. The queue itself is kept, so
/// nothing the user queued is dropped, and what a stopped turn was asked
/// through its inbox waits for the next turn that ends well.
pub(super) async fn send_queued_now(state: &mut LoopState<'_>, agent_id: AgentId) {
    if state.queued.len(agent_id) == 0 {
        return;
    }
    if steer_front(state, agent_id).await {
        return;
    }
    if !stop_turn(state, agent_id).await && !state.hub.is_running(agent_id) {
        start_next(state, agent_id).await;
    }
}

/// Whether the front of `agent_id`'s queue, a message the user typed,
/// went into its running turn. It leaves the queue only once the turn
/// took it, so a turn that no longer takes input leaves the queue as it
/// was. A message the model never saw runs next, already shown
/// (`lifecycle::handle_work_done`).
async fn steer_front(state: &mut LoopState<'_>, agent_id: AgentId) -> bool {
    let Some((text, shown)) = state.queued.front(agent_id).and_then(steerable_text) else {
        return false;
    };
    let text = text.to_string();
    if !steer(state, agent_id, SteerSource::User, &text).await {
        return false;
    }
    state.queued.pop_front(agent_id);
    if !shown {
        AgentUi::new(state.commands.clone(), agent_id)
            .send(UiCommand::UserSteered(text))
            .await;
    }
    hud::send_queued(state, agent_id).await;
    true
}

/// The text of `work`, and whether the chat shows it already, when it is
/// a message the user typed that a running turn can take: text only, a
/// new request, with no context ahead of it.
fn steerable_text(work: &Work) -> Option<(&str, bool)> {
    match work {
        Work::Prompt { prompt, shown }
            if prompt.mentions
                && prompt.attachments.is_empty()
                && prompt.request == Request::New
                && prompt.preamble.is_none() =>
        {
            Some((prompt.text.as_str(), *shown))
        }
        _ => None,
    }
}

/// Stop `agent_id`'s running turn, here or in the cloud, to carry on with
/// the front of its queue, not to give up: what the turn owes through its
/// inbox waits for its next turn that ends well, and its software factory
/// flow stays where it was. `handle_work_done` (or the cloud's
/// `handle_ended`) then starts the front of the queue. Returns whether a
/// turn was stopped.
pub(super) async fn stop_turn(state: &mut LoopState<'_>, agent_id: AgentId) -> bool {
    if state.cloud.cancel(agent_id) {
        info!(%agent_id, "Stopping the cloud turn to run queued work now");
        state.hub.inbox.interrupt(agent_id);
        return true;
    }
    if !state.hub.is_running(agent_id) {
        return false;
    }
    info!(%agent_id, "Cancelling the running turn to run queued work now");
    // A call waiting for an answer holds the turn; deny it so the turn
    // sees the cancellation.
    state.approvals.cancel_agent(agent_id).await;
    let cancelled = state.hub.cancel(agent_id);
    if cancelled {
        state.hub.inbox.interrupt(agent_id);
    }
    cancelled
}

/// Start the oldest work waiting for `agent_id`, if any, where it runs
/// now. A local agent's work goes through the cloud's submit too: one
/// just back from the cloud must first drop its session, which is older
/// than its record.
pub(super) async fn start_next(state: &mut LoopState<'_>, agent_id: AgentId) {
    cloud::start_queued(state, agent_id).await;
}
