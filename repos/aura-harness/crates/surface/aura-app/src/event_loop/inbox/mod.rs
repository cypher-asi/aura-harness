//! Agents talking to each other through their inboxes.
//!
//! A top-level agent reaches its peers with `send_to_agent`, `list_agents`
//! and `get_agent_state` ([`PeerHooks`]), and a channel's coordinator
//! hands them work with `assign` ([`AssignTool`]). An agent's peers:
//!
//! - a coordinator's are the other members of its channel;
//! - a channel member's are the other members of its channel,
//!   the coordinator among them, and the top-level agents of its project;
//! - any other top-level agent's are the top-level agents of its project.
//!
//! Subagents have no peers: like any target that isn't a peer, theirs
//! are reached through the background agents' hooks when those run.
//!
//! A channel member on a cloud machine has the same peers: before each of
//! its turns the machine is told them ([`reach_of`]), and the requests it
//! sends them come back here to be filed ([`MachineMail`]).
//!
//! A message reaches its agent as the prompt of a turn that carries on
//! with its latest task; an assignment is a task of its own instead.
//! While the agent is busy, its sender picks how a message reaches it
//! (`follow_up`): added to the running turn at its next step, stopping
//! that turn to run first, or waiting in the agent's queue, a
//! coordinator's request ahead of the rest. Left out, a follow-up on the
//! work the agent is doing for its sender goes into the running turn and
//! anything else waits. The messages waiting when a turn starts go in
//! together ([`super::gather`]). A message's first line says who
//! sent it and what about and its second names it ([`aura_ui::inbox`]),
//! so chats fold it to one line. Every message also goes to the INBOX
//! tab.
//!
//! A request or an assignment is answered on its own: when the turn that
//! saw it ends, the agent's last words go back as a reply, which closes
//! the todo it was for; a turn that answers several senders gives each
//! its own part (`parts`). Work that stops early tells the sender so, with
//! what the agent said before it stopped. A turn the user stops to carry
//! on (Esc, sending a queued message now, killing its Processes row)
//! doesn't stop the work: what it owes waits for the agent's next turn
//! that ends well. Coordinators answer nobody on their own, as what
//! they write goes to their channel, and replies are never answered. One
//! thread between two agents carries at most [`THREAD_REQUESTS`]
//! requests, so two agents can't keep each other busy forever.
//!
//! - `peers`: who an agent is and the peers it can reach
//! - `messages`: a message sent, and given to its agent
//! - `answers`: what an agent was asked, answered when its turn ends
//! - `parts`: one turn's answer split among the senders it answers
//! - `follow_up`: how a message reaches a busy agent: inject, interrupt
//!   or queue
//! - `hooks`: `send_to_agent`, `list_agents` and `get_agent_state`, and
//!   the requests of members on cloud machines
//! - `assignments`: `assign`
//! - `withdraw`: work a coordinator takes back, or hands to another
//!   member, before it started; it never starts
//! - `saved`: what is owed, queued and undelivered, kept across restarts
//!
//! # Invariants
//!
//! * The channel store is read off the async runtime.
//! * Locks are never held across an `.await`.
//!
//! # Failure modes
//!
//! A channel that cannot be read leaves its agent without channel peers
//! (logged): messages to them fail as to an unknown agent. What is owed,
//! and the inbox messages queued or not yet delivered, survive a restart
//! (`saved`); a message sent after the last save, as the terminal shuts
//! down, is lost.

use super::channels;
use super::mail::{next_mail_id, subject_of};
use super::notices::Notice;
use super::subagents::{assign_tool_definition, lock, AgentHub};
use super::turns::{Prompt, Request, Work};
use super::{submit, LoopState};
use crate::agent_definitions::COORDINATOR_DEFINITION;
use crate::agent_registry::{AgentRegistry, RegisteredAgent};
use async_trait::async_trait;
use aura_core_types::attachments::AttachmentRef;
use aura_core_types::time::now_ms;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_engine::AgentHooks;
use aura_exec_tools::todo::{task_report_line, ASSIGN_TOOL_NAME};
use aura_exec_tools::{
    AgentControlHook, AgentMessage, AgentReadHook, DeliveryMode, Tool, ToolContext, ToolError,
};
use aura_model::{Message, Role};
use aura_store_db::{ChannelRecord, MemberRecord};
use aura_ui::events::MailView;
use aura_ui::inbox::{self, InboxKind};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use tracing::{info, warn};

pub(in crate::event_loop) mod always_on;
mod answers;
mod assignments;
mod cancelled;
mod dropped;
mod follow_up;
pub(in crate::event_loop) mod fresh;
mod hooks;
mod messages;
mod parts;
mod peers;
mod placement;
mod plan_only;
mod questions;
mod refusals;
mod saved;
mod starts;
mod task_start;
#[cfg(test)]
mod tests;
mod withdraw;

pub(super) use answers::{
    answer, answer_seen, answer_turn, give_up, give_up_all, give_up_if_archived, give_up_seen,
    ARCHIVED,
};
pub use assignments::AssignTool;
#[cfg(test)]
pub(crate) use assignments::{assign, AssignArgs};
pub(crate) use cancelled::tell_cancelled;
pub(super) use dropped::{settle_dropped, REMOVED_BY_USER};
#[cfg(test)]
pub(super) use hooks::reach_of_each;
pub use hooks::PeerHooks;
pub(super) use hooks::{reach_of, refresh_reach, MachineMail};
pub(super) use messages::deliver;
#[cfg(test)]
use messages::send;
use messages::{mail_view, new_id, send_letter, shown, Letter};
pub(crate) use peers::{
    agent_channel, archived_member, channel_member, coordinates, member_channel,
};
use peers::{circle, circles_of, Circle, Named, Peer, Relation};
pub(super) use saved::save_now;
pub(in crate::event_loop) use saved::Resume;
#[cfg(test)]
pub(super) use saved::SAVED_FILE;
#[cfg(test)]
pub(super) use saved::{delivered, flush_saved, keep_saved};
pub(super) use saved::{
    restore_saved, restored_queues, resume_prompt_for, resume_saved, save_due, save_paced,
    start_cut_short, start_flush, start_owing, turn_ended,
};
pub(super) use starts::give_up_unstarted;
pub(crate) use task_start::{carried, Carried};
pub(super) use withdraw::{
    give_up_cancelled, is_withdrawn_work, owes_live, take_back, take_withdrawn, withdraw,
    NOT_STARTING,
};

/// Requests one thread between two agents carries; then they have to
/// settle it some other way.
pub(crate) const THREAD_REQUESTS: u32 = 8;

/// What the inboxes keep on the hub.
#[derive(Default)]
pub(crate) struct Inbox {
    #[cfg(test)]
    pub(crate) test_uploads: std::sync::OnceLock<aura_exec_tools::uploads::UploadStore>,
    /// aura-api, where the uploads delivered through the inboxes keep
    /// their durable copy, once the app connected it
    /// ([`crate::event_loop::uploads::connect_api`])
    pub(crate) uploads_api: std::sync::OnceLock<aura_exec_tools::uploads::UploadApi>,
    /// aura-gateway's media generation, signed in as the same user
    pub(crate) generation_api: std::sync::OnceLock<aura_exec_tools::generation::GenerationApi>,
    state: Mutex<State>,
    /// The "not delivered" notices told lately ([`refusals`])
    refusals: refusals::Refusals,
    /// Where `state`'s owed reports are kept between runs
    saved: saved::Keeper,
    /// Whether a new member may be started on a cloud machine
    /// ([`placement`])
    pub(crate) cloud_check: placement::CloudCheck,
    /// Whether coordinators stay on through the user's Stop
    /// ([`always_on`])
    pub(crate) always_on: always_on::AlwaysOn,
}

#[derive(Default)]
struct State {
    /// The requests each agent owes an answer to, oldest first
    owed: HashMap<AgentId, Vec<Owed>>,
    /// Requests each thread has carried
    requests: HashMap<String, u32>,
    /// The subject each two agents last wrote about, whichever wrote
    /// ([`messages::pair`])
    subjects: HashMap<(AgentId, AgentId), String>,
    /// Each agent's last reply: whether it finished, and what it said
    reports: HashMap<AgentId, (bool, String)>,
    /// Each member's last assignment it reported finished, as `(subject,
    /// brief)`, for its card in MEMBERS ([`Inbox::finished_tasks`])
    finished: HashMap<AgentId, (String, String)>,
    /// Agents whose running turn the user stopped ([`Inbox::interrupt`])
    interrupted: HashSet<AgentId>,
    /// Agents the user stopped to carry on, whose reports wait for their
    /// next work ([`Inbox::park`]); the stall sweep leaves them be.
    parked: HashSet<AgentId>,
    /// Explicit stops block automatic work until a new assignment or user
    /// request; a coordinator's lasts only while its stopped turn winds
    /// down ([`always_on`]).
    stopped: HashSet<AgentId>,
    /// How each message on its way to its agent reaches it when the agent
    /// is busy, by message id, when not by waiting in its queue
    /// ([`follow_up`])
    deliveries: HashMap<String, DeliveryMode>,
}

/// Branches kept per owed request; past that the oldest go, and what it
/// pushed is no longer known.
const PUSHES_KEPT: usize = 32;

/// A request or assignment an agent owes an answer to.
#[derive(Debug, Clone)]
struct Owed {
    id: String,
    kind: InboxKind,
    from: AgentId,
    thread: String,
    subject: String,
    /// The sender's todo it is for
    todo: Option<String>,
    /// Whether its sender took it back before it started
    /// ([`withdraw`](withdraw::withdraw)): it must not start
    withdrawn: bool,
    /// Whether its turn starts on a fresh conversation ([`fresh`]): new,
    /// other work for a member that did some before
    fresh: bool,
    /// Whether a turn started on its message ([`take_up`]): that turn, or
    /// the software factory's last turn after it, answers it, whether or
    /// not its message is still in the conversation when the turn ends
    taken: bool,
    /// Whether it follows up work its agent is doing, sent into its
    /// running turn or stopping it ([`follow_up`]): its answer folds into
    /// the report on that work when one turn answers both
    follow_up: bool,
    /// Whether it is an assignment that follows on from what its member
    /// did, so its work builds instead of planning first ([`task_start`])
    follows_on: bool,
    /// The branches the agent pushed since it got it ([`note_push`]), kept
    /// with it across restarts; `None` once that is no longer known (read
    /// from a file that did not keep it, or too many to keep), when its
    /// report can't prove that nothing was pushed
    pushes: Option<Vec<String>>,
    /// What an assignment asked, cut to [`BRIEF_CHARS`], for its member's
    /// card ([`Inbox::assigned_tasks`]); empty for other kinds
    brief: String,
}

/// Characters of an assignment's text kept for its member's card.
const BRIEF_CHARS: usize = 600;

/// `text` trimmed and cut to [`BRIEF_CHARS`], ending in `…` when cut.
fn brief_of(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= BRIEF_CHARS {
        return text.to_string();
    }
    let mut brief: String = text.chars().take(BRIEF_CHARS - 1).collect();
    brief.push('…');
    brief
}

/// `agent` pushed `branch`: note it on what `agent` owes ([`Owed::pushes`])
/// and save that at once, so the report names it even after a restart.
pub(crate) async fn note_push(hub: &Arc<AgentHub>, agent: AgentId, branch: &str) {
    hub.inbox.note_push(agent, branch);
    saved::persist(hub).await;
}

/// [`note_push`] without the save, for a turn whose report goes out right
/// after.
pub(crate) fn note_push_now(hub: &AgentHub, agent: AgentId, branch: &str) {
    hub.inbox.note_push(agent, branch);
}

/// A turn of `agent` starts on `text`: each request `agent` owes whose
/// message `text` carries is taken up by it. Its answer then no longer
/// depends on finding the message in the conversation as the turn ends,
/// which a compaction may have summarized away or a cloud copy may not
/// hold yet.
///
/// Returns whether one of them asks for a fresh conversation: the caller
/// starts one before the turn ([`fresh`]).
pub(in crate::event_loop) fn take_up(hub: &AgentHub, agent: AgentId, text: &str) -> bool {
    let mut state = lock(&hub.inbox.state);
    let Some(owed) = state.owed.get_mut(&agent) else {
        return false;
    };
    let mut fresh = false;
    for request in owed.iter_mut() {
        if !request.taken && text.contains(&inbox::marker(request.kind, &request.id)) {
            request.taken = true;
            fresh |= request.fresh;
        }
    }
    fresh
}

impl Inbox {
    pub(crate) fn set_stopped(&self, agent: AgentId, stopped: bool) {
        let mut state = lock(&self.state);
        if stopped {
            state.stopped.insert(agent);
        } else {
            state.stopped.remove(&agent);
        }
    }

    pub(crate) fn is_stopped(&self, agent: AgentId) -> bool {
        lock(&self.state).stopped.contains(&agent)
    }

    /// Note that the user stopped `agent`'s running turn to carry on, not
    /// to give up: what the turn owes waits for its next turn that ends
    /// well instead of being given up on.
    pub(crate) fn interrupt(&self, agent: AgentId) {
        lock(&self.state).interrupted.insert(agent);
    }

    /// Whether the turn of `agent` that just ended was stopped by the
    /// user ([`Self::interrupt`]). Forgets it either way.
    pub(crate) fn take_interrupted(&self, agent: AgentId) -> bool {
        lock(&self.state).interrupted.remove(&agent)
    }

    /// Note that `agent`'s reports wait, on purpose, for the work the
    /// user starts next: the user stopped its turn to carry on.
    pub(crate) fn park(&self, agent: AgentId) {
        lock(&self.state).parked.insert(agent);
    }

    /// `agent`'s next work starts: its reports wait on that now.
    pub(crate) fn unpark(&self, agent: AgentId) {
        lock(&self.state).parked.remove(&agent);
    }

    /// The agents that owe answers, with the subjects and markers of
    /// what they owe, leaving out those [`Self::park`] parked. Work its
    /// sender took back ([`withdraw`](withdraw::withdraw)) is not owed
    /// any more, so the stall sweep never asks for it back.
    pub(crate) fn owing(&self) -> Vec<(AgentId, Vec<(String, String)>)> {
        let state = lock(&self.state);
        state
            .owed
            .iter()
            .filter(|(agent, _)| !state.parked.contains(agent) && !state.stopped.contains(agent))
            .map(|(agent, owed)| {
                let asks: Vec<(String, String)> = owed
                    .iter()
                    .filter(|owed| !owed.withdrawn)
                    .map(|owed| (owed.subject.clone(), inbox::marker(owed.kind, &owed.id)))
                    .collect();
                (*agent, asks)
            })
            .filter(|(_, asks)| !asks.is_empty())
            .collect()
    }
}

impl Inbox {
    /// `agent` pushed `branch`: every report it owes names it, so the
    /// todo a report closes counts as done only once the branch lands.
    fn note_push(&self, agent: AgentId, branch: &str) {
        let mut state = lock(&self.state);
        for owed in state.owed.get_mut(&agent).into_iter().flatten() {
            let Some(pushes) = &mut owed.pushes else {
                continue;
            };
            if pushes.iter().any(|known| known == branch) {
                continue;
            }
            if pushes.len() >= PUSHES_KEPT {
                owed.pushes = None;
            } else {
                pushes.push(branch.to_string());
            }
        }
    }

    /// How many answers `agent` owes.
    pub(crate) fn owed_by(&self, agent: AgentId) -> usize {
        lock(&self.state).owed.get(&agent).map_or(0, Vec::len)
    }

    /// The todos of `from` that a member owes it a report for, each with
    /// that member: the work `from` handed out and hasn't heard back on.
    /// Work it took back doesn't count.
    pub(crate) fn owed_todos(&self, from: AgentId) -> HashMap<String, AgentId> {
        let state = lock(&self.state);
        state
            .owed
            .iter()
            .flat_map(|(agent, owed)| owed.iter().map(move |owed| (*agent, owed)))
            .filter(|(_, owed)| owed.from == from && !owed.withdrawn)
            .filter_map(|(agent, owed)| Some((owed.todo.clone()?, agent)))
            .collect()
    }

    /// The todos the work `agent` is on is for, each as `(the agent whose
    /// todo it is, its id, the request's subject)`: those of the requests
    /// a turn of `agent` took up, else of its oldest one not taken back.
    /// A push `agent` makes now delivers them.
    pub(crate) fn linked_todos(&self, agent: AgentId) -> Vec<(AgentId, String, String)> {
        let state = lock(&self.state);
        let Some(owed) = state.owed.get(&agent) else {
            return Vec::new();
        };
        let with_todo = || owed.iter().filter(|owed| owed.todo.is_some());
        let taken: Vec<&Owed> = with_todo().filter(|owed| owed.taken).collect();
        let current = if taken.is_empty() {
            with_todo()
                .find(|owed| !owed.withdrawn)
                .into_iter()
                .collect()
        } else {
            taken
        };
        current
            .into_iter()
            .filter_map(|owed| Some((owed.from, owed.todo.clone()?, owed.subject.clone())))
            .collect()
    }

    /// Whether the user stopped `agent` to carry on ([`Self::park`]).
    pub(crate) fn is_parked(&self, agent: AgentId) -> bool {
        lock(&self.state).parked.contains(&agent)
    }

    /// The assignment each member works on, as `(subject, brief)`: the
    /// one a turn took up (still worked on, and reported, even if taken
    /// back since), else its oldest one not taken back. A member that
    /// owes no assignment is left out.
    pub(crate) fn assigned_tasks(&self) -> HashMap<AgentId, (String, String)> {
        let state = lock(&self.state);
        state
            .owed
            .iter()
            .filter_map(|(agent, owed)| {
                let mut assignments = owed
                    .iter()
                    .filter(|owed| owed.kind == InboxKind::Assignment);
                let current = assignments
                    .clone()
                    .find(|owed| owed.taken)
                    .or_else(|| assignments.find(|owed| !owed.withdrawn))?;
                Some((*agent, (current.subject.clone(), current.brief.clone())))
            })
            .collect()
    }

    /// The last assignment each member reported finished, as `(subject,
    /// brief)`: kept, marked done, as its task once it owes none. A
    /// stopped assignment's report clears it.
    pub(crate) fn finished_tasks(&self) -> HashMap<AgentId, (String, String)> {
        lock(&self.state).finished.clone()
    }
}

/// The hub, for the tools of kernels built before it exists; set once it
/// does ([`Self::set`]).
#[derive(Clone, Default)]
pub struct HubLink(Arc<OnceLock<Weak<AgentHub>>>);

impl HubLink {
    /// Point the link at `hub`. Only the first call counts.
    pub fn set(&self, hub: &Arc<AgentHub>) {
        let _ = self.0.set(Arc::downgrade(hub));
    }

    /// The hub, unless it isn't set yet or is gone.
    pub(crate) fn hub(&self) -> Option<Arc<AgentHub>> {
        self.0.get()?.upgrade()
    }
}
