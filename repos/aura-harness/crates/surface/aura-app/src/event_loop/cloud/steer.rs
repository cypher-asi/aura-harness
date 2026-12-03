//! Harness notices sent into a cloud agent's running turn, as a local turn
//! takes them ([`crate::event_loop::steering`]), when the agent's node
//! takes input mid-turn. A notice the turn's model never saw runs next, at
//! the front of the agent's queue.

use std::collections::HashMap;

use aura_agent::took_input;
use aura_core_types::AgentId;
use aura_model::Message;
use parking_lot::Mutex;
use tracing::info;

use super::CloudState;
use crate::event_loop::delivery::prompt_work;
use crate::event_loop::steering::SteerSource;
use crate::event_loop::LoopState;

/// The harness notices sent into each cloud agent's running turn, oldest
/// first, until the turn ends: what its model was to see, and the notice.
#[derive(Default)]
pub(super) struct Steered(Mutex<HashMap<AgentId, Vec<(String, String)>>>);

impl CloudState {
    /// Keep the harness notice `text`, sent into `agent`'s running turn
    /// as `wrapped`, until the turn ends.
    pub(in crate::event_loop) fn note_steered(
        &self,
        agent: AgentId,
        wrapped: String,
        text: String,
    ) {
        let mut steered = self.shared.steered.0.lock();
        steered.entry(agent).or_default().push((wrapped, text));
    }
}

/// Whether the harness notice `text` went into `agent`'s running cloud
/// turn: its node takes input mid-turn, and the hub streams the turn.
pub(in crate::event_loop) fn steered(state: &LoopState<'_>, agent: AgentId, text: &str) -> bool {
    let Some(hub) = state.cloud.hub().filter(|_| state.cloud.is_running(agent)) else {
        return false;
    };
    let wrapped = format!("{}{text}", SteerSource::Harness.prefix());
    if !hub.send_into_turn(agent, wrapped.clone()) {
        return false;
    }
    state.cloud.note_steered(agent, wrapped, text.to_string());
    info!(%agent, "Sent notice into the running cloud turn");
    true
}

/// Put the notices sent into `agent`'s turn, which just ended, that its
/// conversation `messages` doesn't show the model got at the front of its
/// queue, the oldest to run first. Without a conversation to tell by, all
/// of them: a notice run twice beats one lost.
pub(super) fn requeue_unseen(
    state: &mut LoopState<'_>,
    agent: AgentId,
    messages: Option<&[Message]>,
) {
    let sent = state.cloud.shared.steered.0.lock().remove(&agent);
    for text in unseen(sent.unwrap_or_default(), messages).into_iter().rev() {
        let work = prompt_work(SteerSource::Harness, text, false);
        state.queued.push_front(agent, work);
    }
}

/// The notices of `sent` that `messages` doesn't show the model got.
fn unseen(sent: Vec<(String, String)>, messages: Option<&[Message]>) -> Vec<String> {
    sent.into_iter()
        .filter(|(wrapped, _)| !messages.is_some_and(|messages| took_input(messages, wrapped)))
        .map(|(_, text)| text)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(texts: &[&str]) -> Vec<(String, String)> {
        let label = SteerSource::Harness.prefix();
        texts
            .iter()
            .map(|text| (format!("{label}{text}"), (*text).to_string()))
            .collect()
    }

    #[test]
    fn a_notice_the_conversation_lacks_runs_again() {
        let label = SteerSource::Harness.prefix();
        let messages = vec![
            Message::user("task"),
            Message::user(format!("tool output\n\n{label}seen")),
        ];
        assert_eq!(
            unseen(sent(&["seen", "late"]), Some(&messages)),
            vec!["late".to_string()]
        );
    }

    #[test]
    fn without_a_conversation_every_notice_runs_again_in_order() {
        assert_eq!(
            unseen(sent(&["first", "second"]), None),
            vec!["first".to_string(), "second".to_string()]
        );
    }
}
