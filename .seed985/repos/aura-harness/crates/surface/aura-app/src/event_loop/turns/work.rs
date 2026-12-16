//! What an agent is asked to do: a message for the model, or other work.

use aura_core_types::attachments::AttachmentRef;
use aura_core_types::PromptOrigin;

/// A message for the model, with what the user attached to it.
#[derive(Clone)]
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
    /// Who it is from, set by the constructor that made it and never read
    /// from model output or tool arguments: the chat, the record and the
    /// cloud node all name this sender
    pub origin: PromptOrigin,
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
    /// A restart resumes the surviving cloud turn rather than queuing a
    /// second turn behind it. The topic survives the saved work queue.
    pub(in crate::event_loop) fn restart_resume(text: String) -> Self {
        Self {
            topic: Some("restart_resume".into()),
            ..Self::notice(text)
        }
    }

    pub(in crate::event_loop) fn resumes_existing(&self) -> bool {
        self.origin == PromptOrigin::Harness && self.topic.as_deref() == Some("restart_resume")
    }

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
            origin: PromptOrigin::User,
        }
    }

    /// A message written by the harness for something the user asked,
    /// given to the model as is. The harness wrote it, so it is the
    /// harness's.
    pub(in crate::event_loop) const fn plain(text: String) -> Self {
        Self {
            text,
            mentions: false,
            attachments: Vec::new(),
            request: Request::New,
            preamble: None,
            topic: None,
            urgent: true,
            origin: PromptOrigin::Harness,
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
            origin: PromptOrigin::Harness,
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
            origin: PromptOrigin::Harness,
        }
    }

    /// A message from another agent's inbox (see
    /// [`crate::event_loop::inbox`]): a [`Request::New`] for work handed
    /// out, else a [`Request::Resume`]. It is from the agent its header,
    /// which the harness wrote from the sender it authenticated, names;
    /// a prompt the harness's own flows send this way, with no header, is
    /// the harness's.
    pub(in crate::event_loop) fn inbox(text: String, request: Request) -> Self {
        let origin = inbox_origin(&text);
        Self {
            text,
            mentions: false,
            attachments: Vec::new(),
            request,
            preamble: None,
            topic: None,
            urgent: false,
            origin,
        }
    }
}

/// Who `text`, a prompt the harness built for an agent's inbox, is from:
/// the agent its header names, else the harness.
pub(in crate::event_loop) fn inbox_origin(text: &str) -> PromptOrigin {
    aura_ui::inbox::origin_of(text).unwrap_or(PromptOrigin::Harness)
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
