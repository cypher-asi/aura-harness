//! Work waiting for busy agents.
//!
//! Every entry gets an id when it is queued, stable while it waits, so the
//! UI can name the entry it removes, edits, moves or sends now even after
//! the queue changed under it. Ids come from one counter shared by every
//! agent and are never reused within a run.
//!
//! An agent with an empty queue has no entry in the map, so "has queued
//! work" is a map lookup.
//!
//! # Order
//!
//! Urgent work ([`is_urgent`]: what the user typed or asked for, and the
//! messages their senders marked urgent, a coordinator's and the merge
//! queue's) waits behind the urgent work at the front of its queue, the
//! rest at the back, each oldest first. Work put at the front counts as
//! urgent. A harness notice on a topic that already waits takes the
//! waiting one's text instead, keeping its place, so one notice per
//! topic waits. The user's moves change the order as they like.

use super::standing::QueueCounts;
use super::turns::Work;
use aura_core_types::attachments::AttachmentRef;
use aura_core_types::AgentId;
use aura_ui::events::QueuedItemView;
use std::collections::{HashMap, VecDeque};
use std::time::Instant;

/// One piece of queued work and its id.
pub(super) struct Queued {
    pub id: u64,
    pub work: Work,
    /// Whether it waits ahead of the work that isn't
    pub urgent: bool,
    /// When it was queued
    pub queued_at: Instant,
}

impl Queued {
    fn new(id: u64, work: Work, urgent: bool) -> Self {
        Self {
            id,
            work,
            urgent,
            queued_at: Instant::now(),
        }
    }
}

/// What became of an edit of a queued entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EditOutcome {
    /// The message has the new text
    Applied,
    /// No entry has that id: it started, or was removed
    Gone,
    /// The entry is work other than a message, which has no text to edit
    NotAMessage,
}

impl EditOutcome {
    /// What to tell the user about an edit that was not applied.
    pub(super) const fn warning(self) -> Option<&'static str> {
        match self {
            Self::Applied => None,
            Self::Gone => Some("That message already started; your edit wasn't applied"),
            Self::NotAMessage => Some("Only queued messages can be edited"),
        }
    }
}

/// Queues of the agents, in the order their work runs.
#[derive(Default)]
pub(super) struct WorkQueues {
    by_agent: HashMap<AgentId, VecDeque<Queued>>,
    next_id: u64,
    /// How long each queue is, kept for the agents' peers as every
    /// change happens ([`super::standing`]), so no path that changes a
    /// queue leaves its count behind
    counts: QueueCounts,
}

impl WorkQueues {
    /// Empty queues whose lengths are kept in `counts`.
    pub(super) fn counted(counts: QueueCounts) -> Self {
        Self {
            counts,
            ..Self::default()
        }
    }

    fn fresh_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Keep `agent_id`'s count as long as its queue now is.
    fn count(&self, agent_id: AgentId) {
        let mut counts = self
            .counts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match self.len(agent_id) {
            0 => counts.remove(&agent_id),
            len => counts.insert(agent_id, len),
        };
    }

    /// Queue `work` for `agent_id`: urgent work behind the urgent work at
    /// the front of its queue, the rest at the back. A notice on a topic
    /// that waits already takes the waiting one's text instead.
    pub(super) fn push_back(&mut self, agent_id: AgentId, work: Work) {
        let Some(work) = self.supersede(agent_id, work) else {
            return;
        };
        let urgent = is_urgent(&work);
        let id = self.fresh_id();
        let queue = self.by_agent.entry(agent_id).or_default();
        let at = if urgent {
            queue.iter().take_while(|queued| queued.urgent).count()
        } else {
            queue.len()
        };
        queue.insert(at, Queued::new(id, work, urgent));
        self.count(agent_id);
    }

    /// Queue `work` behind everything `agent_id` waits for, whatever it
    /// is: a saved queue comes back in its own order.
    pub(super) fn push_last(&mut self, agent_id: AgentId, work: Work) {
        let urgent = is_urgent(&work);
        let id = self.fresh_id();
        self.by_agent
            .entry(agent_id)
            .or_default()
            .push_back(Queued::new(id, work, urgent));
        self.count(agent_id);
    }

    /// Queue `work` ahead of what `agent_id` already waits for.
    pub(super) fn push_front(&mut self, agent_id: AgentId, work: Work) {
        let id = self.fresh_id();
        self.by_agent
            .entry(agent_id)
            .or_default()
            .push_front(Queued::new(id, work, true));
        self.count(agent_id);
    }

    /// Put the text of `work`, a notice on a topic, in place of the
    /// queued prompt of `agent_id` on the same topic, when one waits.
    /// Gives `work` back when none does.
    fn supersede(&mut self, agent_id: AgentId, work: Work) -> Option<Work> {
        let Work::Prompt { prompt, shown } = work else {
            return Some(work);
        };
        let waiting = prompt.topic.as_deref().and_then(|topic| {
            self.by_agent
                .get_mut(&agent_id)?
                .iter_mut()
                .find_map(|queued| match &mut queued.work {
                    Work::Prompt { prompt: old, .. } if old.topic.as_deref() == Some(topic) => {
                        Some(old)
                    }
                    _ => None,
                })
        });
        match waiting {
            Some(old) => {
                old.text = prompt.text;
                None
            }
            None => Some(Work::Prompt { prompt, shown }),
        }
    }

    /// Take the work `agent_id` runs next, with when it was queued.
    pub(super) fn take_front(&mut self, agent_id: AgentId) -> Option<Queued> {
        let queue = self.by_agent.get_mut(&agent_id)?;
        let next = queue.pop_front();
        if queue.is_empty() {
            self.by_agent.remove(&agent_id);
        }
        self.count(agent_id);
        next
    }

    /// Take the work `agent_id` runs next.
    pub(super) fn pop_front(&mut self, agent_id: AgentId) -> Option<Work> {
        self.take_front(agent_id).map(|queued| queued.work)
    }

    /// The work `agent_id` runs next, left queued.
    pub(super) fn front(&self, agent_id: AgentId) -> Option<&Work> {
        self.by_agent
            .get(&agent_id)?
            .front()
            .map(|queued| &queued.work)
    }

    /// How much work waits for `agent_id`.
    pub(super) fn len(&self, agent_id: AgentId) -> usize {
        self.by_agent.get(&agent_id).map_or(0, VecDeque::len)
    }

    /// Whether no agent has queued work.
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.by_agent.is_empty()
    }

    /// Drop the work waiting for `agent_id`.
    pub(super) fn drop_all(&mut self, agent_id: AgentId) {
        self.by_agent.remove(&agent_id);
        self.count(agent_id);
    }

    /// Drop the prompts waiting for `agent_id` on `topic`. Returns how
    /// many there were.
    pub(super) fn drop_topic(&mut self, agent_id: AgentId, topic: &str) -> usize {
        let Some(queue) = self.by_agent.get_mut(&agent_id) else {
            return 0;
        };
        let before = queue.len();
        queue.retain(|queued| topic_of(&queued.work) != Some(topic));
        let dropped = before - queue.len();
        if queue.is_empty() {
            self.by_agent.remove(&agent_id);
        }
        self.count(agent_id);
        dropped
    }

    /// Drop every agent's queue.
    pub(super) fn clear(&mut self) {
        self.by_agent.clear();
        self.counts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }

    fn position(&self, agent_id: AgentId, id: u64) -> Option<usize> {
        self.by_agent
            .get(&agent_id)?
            .iter()
            .position(|queued| queued.id == id)
    }

    /// Take entry `id` of `agent_id` out of its queue, if it is there.
    pub(super) fn remove(&mut self, agent_id: AgentId, id: u64) -> Option<Work> {
        let at = self.position(agent_id, id)?;
        let queue = self.by_agent.get_mut(&agent_id)?;
        let removed = queue.remove(at);
        if queue.is_empty() {
            self.by_agent.remove(&agent_id);
        }
        self.count(agent_id);
        removed.map(|queued| queued.work)
    }

    /// The text of queued message `id` of `agent_id`, if it is one.
    pub(super) fn text_of(&self, agent_id: AgentId, id: u64) -> Option<String> {
        let queued = self
            .by_agent
            .get(&agent_id)?
            .iter()
            .find(|queued| queued.id == id)?;
        match &queued.work {
            Work::Prompt { prompt, .. } => Some(prompt.text.clone()),
            Work::Command { .. } | Work::Compact { .. } | Work::Build { .. } => None,
        }
    }

    /// Move entry `id` of `agent_id` to index `to`, clamped to the queue.
    /// Returns whether it was there.
    pub(super) fn move_to(&mut self, agent_id: AgentId, id: u64, to: usize) -> bool {
        let Some(at) = self.position(agent_id, id) else {
            return false;
        };
        let Some(queue) = self.by_agent.get_mut(&agent_id) else {
            return false;
        };
        let Some(entry) = queue.remove(at) else {
            return false;
        };
        let to = to.min(queue.len());
        queue.insert(to, entry);
        true
    }

    /// Replace the text of queued message `id` of `agent_id`, keeping its
    /// mentions and the attachments `text` still names (and any with no
    /// chip), then adding `added`, the ones attached in the edit. Other
    /// work is left as it is.
    pub(super) fn edit(
        &mut self,
        agent_id: AgentId,
        id: u64,
        (text, added): (String, Vec<AttachmentRef>),
    ) -> EditOutcome {
        let Some(queued) = self
            .by_agent
            .get_mut(&agent_id)
            .and_then(|queue| queue.iter_mut().find(|queued| queued.id == id))
        else {
            return EditOutcome::Gone;
        };
        match &mut queued.work {
            Work::Prompt { prompt, .. } => {
                prompt.attachments.retain(|kept| {
                    kept.chip()
                        .is_none_or(|chip| text.contains(chip.as_str()))
                });
                prompt.attachments.extend(added);
                prompt.text = text;
                EditOutcome::Applied
            }
            Work::Command { .. } | Work::Compact { .. } | Work::Build { .. } => {
                EditOutcome::NotAMessage
            }
        }
    }

    /// The queue of `agent_id` as the UI shows it.
    pub(super) fn views(&self, agent_id: AgentId) -> Vec<QueuedItemView> {
        self.by_agent
            .get(&agent_id)
            .map(|queue| queue.iter().map(view).collect())
            .unwrap_or_default()
    }

    /// Every queued item with its agent, the agents in hex order and each
    /// queue in the order it runs: what survives a restart
    /// ([`super::inbox`]).
    pub(super) fn items(&self) -> Vec<(AgentId, &Work)> {
        let mut agents: Vec<(&AgentId, &VecDeque<Queued>)> = self.by_agent.iter().collect();
        agents.sort_by_cached_key(|(agent, _)| agent.to_hex());
        agents
            .into_iter()
            .flat_map(|(agent, queue)| queue.iter().map(move |queued| (*agent, &queued.work)))
            .collect()
    }

    /// Whether `agent`'s queue holds a prompt saying `text`.
    pub(super) fn has_prompt(&self, agent: AgentId, text: &str) -> bool {
        self.by_agent.get(&agent).is_some_and(|queue| {
            queue.iter().any(
                |queued| matches!(&queued.work, Work::Prompt { prompt, .. } if prompt.text == text),
            )
        })
    }
}

/// Whether `work` waits ahead of the rest of its queue: what the user
/// typed or asked for, and the messages their senders marked urgent.
fn is_urgent(work: &Work) -> bool {
    match work {
        Work::Prompt { prompt, .. } => prompt.urgent,
        Work::Command { .. } | Work::Compact { .. } | Work::Build { .. } => true,
    }
}

/// The topic of `work`, a notice on one.
fn topic_of(work: &Work) -> Option<&str> {
    match work {
        Work::Prompt { prompt, .. } => prompt.topic.as_deref(),
        Work::Command { .. } | Work::Compact { .. } | Work::Build { .. } => None,
    }
}

/// `queued` as the UI shows it: a message's text, or a label naming the
/// command that typed the other work.
fn view(queued: &Queued) -> QueuedItemView {
    let (text, editable) = match &queued.work {
        Work::Prompt { prompt, .. } => (prompt.text.clone(), true),
        Work::Command { command, .. } => (format!("! {command}"), false),
        Work::Compact { focus } => (with_argument("/compact", focus.as_deref()), false),
        Work::Build { path } => (with_argument("/build", path.as_deref()), false),
    };
    QueuedItemView {
        id: queued.id,
        text,
        editable,
        urgent: queued.urgent,
    }
}

fn with_argument(command: &str, argument: Option<&str>) -> String {
    match argument {
        Some(argument) if !argument.trim().is_empty() => format!("{command} {argument}"),
        _ => command.to_string(),
    }
}

#[cfg(test)]
mod tests;
