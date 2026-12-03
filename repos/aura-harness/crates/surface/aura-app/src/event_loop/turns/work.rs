//! What an agent is asked to do: a message for the model, or other work.

use aura_core_types::attachments::AttachmentRef;

/// A message for the model, with what the user attached to it.
pub(in crate::event_loop) struct Prompt {
    /// The message as typed; the chat and the record keep this
    pub text: String,
    /// Whether `@path` words in `text` attach files. Only text the user
    /// typed has mentions; a harness notice may quote `@` words verbatim.
    pub mentions: bool,
    /// Images and files attached to the message, staged in the app's
    /// upload store
    pub attachments: Vec<AttachmentRef>,
    /// What its turn is on the agent's task board
    pub request: Request,
    /// Context the model gets ahead of `text`, which the chat and the
    /// record leave out (a coordinator's channel digest)
    pub preamble: Option<String>,
    /// What a harness notice is about
    /// ([`crate::event_loop::notices::Notice::topic`]): a later notice on
    /// it takes this one's place while it waits
    pub topic: Option<String>,
    /// Whether it waits ahead of the other messages in its agent's queue
    /// ([`crate::event_loop::queue`])
    pub urgent: bool,
}

/// What a prompt's turn is on the agent's task board (see
/// [`crate::event_loop::tasks`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::event_loop) enum Request {
    /// A new request
    New,
    /// The request that builds the agent's plan (`/build` or "implement")
    Build,
    /// No request: a harness notice carries on with the agent's latest
    /// task, which it is about
    Resume,
}

impl Prompt {
    /// A message typed by the user, with what was attached to it.
    pub(in crate::event_loop) const fn typed(
        text: String,
        attachments: Vec<AttachmentRef>,
    ) -> Self {
        Self {
            text,
            mentions: true,
            attachments,
            request: Request::New,
            preamble: None,
            topic: None,
            urgent: true,
        }
    }

    /// A message written by the harness for something the user asked,
    /// given to the model as is.
    pub(in crate::event_loop) const fn plain(text: String) -> Self {
        Self {
            text,
            mentions: false,
            attachments: Vec::new(),
            request: Request::New,
            preamble: None,
            topic: None,
            urgent: true,
        }
    }

    /// The message that starts building the agent's plan.
    pub(in crate::event_loop) const fn build(text: String) -> Self {
        Self {
            text,
            mentions: false,
            attachments: Vec::new(),
            request: Request::Build,
            preamble: None,
            topic: None,
            urgent: false,
        }
    }

    /// A notice from the harness, such as a background job ending.
    pub(in crate::event_loop) const fn notice(text: String) -> Self {
        Self {
            text,
            mentions: false,
            attachments: Vec::new(),
            request: Request::Resume,
            preamble: None,
            topic: None,
            urgent: false,
        }
    }

    /// A message from another agent's inbox (see
    /// [`crate::event_loop::inbox`]): a [`Request::New`] for work handed
    /// out, else a [`Request::Resume`].
    pub(in crate::event_loop) const fn inbox(text: String, request: Request) -> Self {
        Self {
            text,
            mentions: false,
            attachments: Vec::new(),
            request,
            preamble: None,
            topic: None,
            urgent: false,
        }
    }
}

/// Something the user asked an agent to do.
pub(in crate::event_loop) enum Work {
    /// A message for the model. `shown` is whether the chat already shows
    /// it.
    Prompt { prompt: Prompt, shown: bool },
    /// A shell command typed in the chat, run in a terminal `cols` wide.
    Command { command: String, cols: u16 },
    /// Summarize the older history now, keeping `focus` in particular.
    Compact { focus: Option<String> },
    /// Implement the plan at `path` (`/build`), or the agent's latest plan.
    Build { path: Option<String> },
}
