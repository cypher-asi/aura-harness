//! Messages for an agent whose turn is running.
//!
//! Instead of waiting for the turn to end, a message goes straight into
//! the running agent loop, which adds it to the conversation before its
//! next model call. A message that arrives just as the turn finishes may
//! never reach the model; [`Steering::finish`] finds those so the event
//! loop can run them as the next turn instead of dropping them.

use super::subagents::lock;
use aura_agent::{took_input, AgentRunnerHandle, SessionId, UserInput};
use aura_core_types::PromptOrigin;
use aura_model::Message;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

/// Who a mid-turn message is from, which decides how the model sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SteerSource {
    /// Typed by the user.
    User,
    /// Written by the harness, e.g. a background job exiting. Run as a
    /// turn of its own, it carries on with the agent's latest task rather
    /// than starting one (see [`super::tasks`]).
    Harness,
    /// Another agent's inbox message following up the work the agent is
    /// on, sent into its turn ([`super::inbox`]). Its next lines are the
    /// message's own, so the chat folds it like any inbox message.
    Inbox,
}

/// The line an inbox message sent into a running turn opens with.
pub(crate) const INBOX_LABEL: &str = aura_ui::inbox::FOLLOW_UP_LABEL;

impl SteerSource {
    pub(crate) const fn prefix(self) -> &'static str {
        match self {
            Self::User => aura_ui::inbox::USER_STEER_LABEL,
            Self::Harness => aura_ui::inbox::HARNESS_LABEL,
            Self::Inbox => INBOX_LABEL,
        }
    }

    /// Who `text`, sent from this source, is from: the user, the harness,
    /// or the agent the inbox message's header (which the harness wrote)
    /// names.
    pub(crate) fn origin(self, text: &str) -> PromptOrigin {
        match self {
            Self::User => PromptOrigin::User,
            Self::Harness => PromptOrigin::Harness,
            Self::Inbox => super::turns::inbox_origin(text),
        }
    }
}

/// A message sent into a turn, as sent, with where it came from.
pub(crate) type SentText = (SteerSource, String);

/// A message sent into a turn: what the model sees and what was sent.
struct Sent {
    source: SteerSource,
    wrapped: String,
    text: String,
}

/// Mid-turn input for one running turn.
#[derive(Clone)]
pub(crate) struct Steering {
    handle: AgentRunnerHandle,
    sent: Arc<Mutex<Vec<Sent>>>,
}

impl Steering {
    pub(crate) fn new(cancel: &CancellationToken) -> Self {
        Self {
            handle: AgentRunnerHandle::new(SessionId::new_v4(), cancel.clone()),
            sent: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub(crate) fn handle(&self) -> &AgentRunnerHandle {
        &self.handle
    }

    /// Send `text` into the running turn, with the model getting `body`:
    /// the text itself, or the text with mentioned files appended. A
    /// message the model never got runs next as `text`, so it is expanded
    /// again then. A user's message is urgent: it stops the turn's model
    /// call under way, so the turn reads it at once instead of after the
    /// call ([`AgentRunnerHandle::send_urgent_input`]). Returns `false`
    /// when the turn already stopped taking input.
    pub(crate) async fn send(&self, source: SteerSource, text: String, body: String) -> bool {
        let wrapped = format!("{}{body}", source.prefix());
        let input = UserInput::Message(wrapped.clone());
        let sent = if source == SteerSource::User {
            self.handle.send_urgent_input(input).await
        } else {
            self.handle.send_user_input(input).await
        };
        let delivered = sent.is_ok();
        if delivered {
            lock(&self.sent).push(Sent {
                source,
                wrapped,
                text,
            });
        }
        delivered
    }

    /// Stop taking input and split what was sent into messages the model
    /// saw and messages it never got, both oldest first, each with where
    /// it came from.
    pub(crate) fn finish(&self, messages: &[Message]) -> (Vec<SentText>, Vec<SentText>) {
        self.handle.close();
        let sent = std::mem::take(&mut *lock(&self.sent));
        let (seen, unseen): (Vec<Sent>, Vec<Sent>) = sent
            .into_iter()
            .partition(|sent| took_input(messages, &sent.wrapped));
        let sources = |sent: Vec<Sent>| sent.into_iter().map(|s| (s.source, s.text)).collect();
        (sources(seen), sources(unseen))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn finish_separates_seen_from_unseen_messages() {
        let steering = Steering::new(&CancellationToken::new());
        let send = |source, text: &str, body: &str| {
            steering.send(source, text.to_string(), body.to_string())
        };
        assert!(send(SteerSource::User, "first @a.rs", "first @a.rs\n\nfile").await);
        assert!(send(SteerSource::Harness, "second @b.rs", "second @b.rs\n\nfile").await);
        let messages = vec![
            Message::user("task"),
            Message::assistant("working"),
            Message::user(format!("{}first @a.rs\n\nfile", SteerSource::User.prefix())),
        ];

        let (seen, unseen) = steering.finish(&messages);

        assert_eq!(seen, vec![(SteerSource::User, "first @a.rs".to_string())]);
        assert_eq!(
            unseen,
            vec![(SteerSource::Harness, "second @b.rs".to_string())],
            "a message the model never got runs again as typed"
        );
        assert!(
            !send(SteerSource::User, "late", "late").await,
            "closed after finish"
        );
    }

    #[test]
    fn each_source_names_its_true_sender() {
        let mail = aura_ui::inbox::header(
            aura_ui::inbox::InboxKind::Request,
            "1",
            "COO2",
            "coordinator",
            "Footer",
        );
        assert_eq!(SteerSource::User.origin("x"), PromptOrigin::User);
        assert_eq!(SteerSource::Harness.origin(&mail), PromptOrigin::Harness);
        assert_eq!(
            SteerSource::Inbox.origin(&mail),
            PromptOrigin::agent(None, "COO2", "coordinator")
        );
        assert_eq!(
            SteerSource::Inbox.origin("no header"),
            PromptOrigin::Harness
        );
    }
}
