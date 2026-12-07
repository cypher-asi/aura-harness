//! Harness notices and inbox follow-ups sent into a cloud agent's running
//! turn, as a local turn takes them ([`crate::event_loop::steering`]),
//! when the agent's node takes input mid-turn. A message the turn's model
//! never saw runs next, at the front of the agent's queue.

use std::collections::HashMap;

use aura_agent::took_input;
use aura_core_protocol::TurnInput;
use aura_core_types::AgentId;
use aura_model::Message;
use parking_lot::Mutex;
use tracing::info;

use super::CloudState;
use crate::event_loop::delivery::prompt_work;
use crate::event_loop::steering::SteerSource;
use crate::event_loop::LoopState;

/// A message sent into a cloud agent's running turn: who it is from,
/// what its model was to see, and the message.
type SentIn = (SteerSource, String, String);

/// The messages sent into each cloud agent's running turn, oldest first,
/// until the turn ends.
#[derive(Default)]
pub(super) struct Steered(Mutex<HashMap<AgentId, Vec<SentIn>>>);

impl CloudState {
    /// Keep `text` from `source`, sent into `agent`'s running turn as
    /// `wrapped`, until the turn ends.
    pub(in crate::event_loop) fn note_steered(
        &self,
        agent: AgentId,
        source: SteerSource,
        wrapped: String,
        text: String,
    ) {
        let mut steered = self.shared.steered.0.lock();
        steered
            .entry(agent)
            .or_default()
            .push((source, wrapped, text));
    }
}

/// Whether `text` from `source` went into `agent`'s running cloud turn:
/// its node takes input mid-turn, and the hub streams the turn. A user's
/// message also cuts short the commands the turn runs ([`turn_input`]).
pub(in crate::event_loop) fn steered(
    state: &LoopState<'_>,
    agent: AgentId,
    source: SteerSource,
    text: &str,
) -> bool {
    let Some(hub) = state.cloud.hub().filter(|_| state.cloud.is_running(agent)) else {
        return false;
    };
    let wrapped = format!("{}{text}", source.prefix());
    if !hub.send_into_turn(agent, turn_input(source, text, wrapped.clone())) {
        return false;
    }
    state
        .cloud
        .note_steered(agent, source, wrapped, text.to_string());
    info!(%agent, ?source, "Sent a message into the running cloud turn");
    true
}

/// The input that gives a cloud turn `wrapped`, the message `text` from
/// `source`, saying who it is from. Only a user's message cuts short the
/// foreground commands the turn runs, so its next step reads it; notices
/// and follow-ups wait for the step.
fn turn_input(source: SteerSource, text: &str, wrapped: String) -> TurnInput {
    TurnInput {
        content: wrapped,
        origin: Some(source.origin(text).into()),
        stop_commands: source == SteerSource::User,
    }
}

/// Put the messages sent into `agent`'s turn, which just ended, that its
/// conversation `messages` doesn't show the model got at the front of its
/// queue, the oldest to run first. Without a conversation to tell by, all
/// of them: a message run twice beats one lost. A user's message is in
/// the chat already, so its turn doesn't show it again.
pub(super) fn requeue_unseen(
    state: &mut LoopState<'_>,
    agent: AgentId,
    messages: Option<&[Message]>,
) {
    let sent = state.cloud.shared.steered.0.lock().remove(&agent);
    for (source, text) in unseen(sent.unwrap_or_default(), messages).into_iter().rev() {
        let work = prompt_work(source, text, true);
        state.queued.push_front(agent, work);
    }
}

/// The messages of `sent` that `messages` doesn't show the model got.
fn unseen(sent: Vec<SentIn>, messages: Option<&[Message]>) -> Vec<(SteerSource, String)> {
    sent.into_iter()
        .filter(|(_, wrapped, _)| !messages.is_some_and(|messages| took_input(messages, wrapped)))
        .map(|(source, _, text)| (source, text))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(texts: &[&str]) -> Vec<SentIn> {
        let source = SteerSource::Harness;
        texts
            .iter()
            .map(|text| {
                (
                    source,
                    format!("{}{text}", source.prefix()),
                    (*text).to_string(),
                )
            })
            .collect()
    }

    fn harness(texts: &[&str]) -> Vec<(SteerSource, String)> {
        texts
            .iter()
            .map(|text| (SteerSource::Harness, (*text).to_string()))
            .collect()
    }

    #[test]
    fn only_a_user_s_message_stops_the_turn_s_commands() {
        let cases = [
            (SteerSource::User, true),
            (SteerSource::Harness, false),
            (SteerSource::Inbox, false),
        ];
        for (source, stops) in cases {
            let input = turn_input(source, "text", "wrapped".into());
            assert_eq!(input.content, "wrapped");
            assert!(input.origin.is_some(), "{source:?}");
            assert_eq!(input.stop_commands, stops, "{source:?}");
        }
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
            harness(&["late"])
        );
    }

    #[test]
    fn without_a_conversation_every_notice_runs_again_in_order() {
        assert_eq!(
            unseen(sent(&["first", "second"]), None),
            harness(&["first", "second"])
        );
    }

    #[test]
    fn an_unseen_follow_up_keeps_where_it_came_from() {
        let source = SteerSource::Inbox;
        let text = "COO2: Footer\n(inbox message 1a from COO2, coordinator)\n\nKeep the tabs.";
        let sent = vec![(
            source,
            format!("{}{text}", source.prefix()),
            text.to_string(),
        )];
        let messages = vec![Message::user("task")];
        assert_eq!(
            unseen(sent, Some(&messages)),
            vec![(SteerSource::Inbox, text.to_string())]
        );
    }
}
