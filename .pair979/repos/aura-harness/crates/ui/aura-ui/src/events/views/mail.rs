//! Messages between agents, for the INBOX tab.

/// One message between two agents, for the Kernel panel's INBOX tab.
/// Messages with the same `thread_id` are one conversation, the way an
/// email subject groups mail.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MailView {
    /// Unique per message, in the order messages were sent
    pub id: u64,
    /// The conversation the message belongs to
    pub thread_id: String,
    /// The conversation's subject
    pub subject: String,
    /// Hex id of the sender
    pub from_id: String,
    /// Sender's display name
    pub from_name: String,
    /// Hex id of the recipient
    pub to_id: String,
    /// Recipient's display name
    pub to_name: String,
    /// An answer or a finished task's result, rather than a new request
    pub reply: bool,
    /// Message body
    pub text: String,
    /// When it was sent, in Unix milliseconds
    pub sent_ms: u64,
}

/// How an inbox message reached an agent whose turn was running
/// (`aura-app`'s `inbox::follow_up`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MailDelivery {
    /// Added to the running turn at its next step
    Injected,
    /// Meant for the running turn, which no longer took input: it waits
    /// for the turn to end
    Waiting,
    /// It stopped the running turn, to run first
    Interrupted,
}

impl MailDelivery {
    /// The delivery mode the sender asked for: `inject` or `interrupt`.
    #[must_use]
    pub const fn mode(self) -> &'static str {
        match self {
            Self::Injected | Self::Waiting => "inject",
            Self::Interrupted => "interrupt",
        }
    }

    /// What a chat adds after the message's headline: how it went.
    #[must_use]
    pub const fn outcome(self) -> &'static str {
        match self {
            Self::Injected => "added to the running turn",
            Self::Waiting => "its turn couldn't take it now, so it waits for the turn to end",
            Self::Interrupted => "stopped the running turn to run this now",
        }
    }
}

/// An inbox message given to an agent whose turn was running, for its
/// chat: the whole message as the agent gets it, and how it went.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SteeredMail {
    /// The inbox prompt: its header, naming line and body
    pub prompt: String,
    pub delivery: MailDelivery,
}
