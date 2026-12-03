//! Where a socket attached to a run again stops replaying and goes live.
//!
//! A socket attached to a chat run first replays what the run sent
//! before, some of which the chat may show already. While it replays,
//! the socket is [`Shown::Quiet`]: the chat is shown from the record as
//! the hub copies it. A node that marks the end of the replay
//! ([`aura_core_protocol::PROGRESS_REPLAYED`]) lets the socket go
//! [`Shown::Live`] there: the record is copied, the chat shown from it
//! ([`RemoteEvent::CaughtUp`]), then the replayed events of the step
//! under way, which the record doesn't hold yet, and what follows.
//!
//! ## Invariants
//!
//! - The seam between record and stream is the last step boundary: the
//!   end of a model call or of a tool call, which is when the node
//!   commits what the step made. Events before it are in the record.
//! - A node that sends no marker leaves the socket [`Shown::Quiet`] to
//!   the turn's end, as before markers.

use aura_core_protocol::{OutboundMessage, PROGRESS_REPLAYED};

use super::{RemoteEvent, Shown};

/// What a socket of a run shows as it goes, and what it replayed of the
/// step under way while it was quiet.
#[derive(Debug)]
pub(super) struct Showing {
    shown: Shown,
    /// Replayed events since the last step boundary.
    tail: Vec<RemoteEvent>,
}

impl Showing {
    /// A socket that starts out showing as `shown` says.
    pub(super) const fn new(shown: Shown) -> Self {
        Self {
            shown,
            tail: Vec::new(),
        }
    }

    /// What it shows now.
    pub(super) const fn shown(&self) -> Shown {
        self.shown
    }

    /// Keep `event`, replayed while quiet: a step boundary starts the
    /// tail afresh, since the record holds what came before it.
    pub(super) fn keep(&mut self, event: RemoteEvent) {
        let boundary = matches!(
            event,
            RemoteEvent::ModelCallEnd | RemoteEvent::ToolResult { .. }
        );
        if boundary {
            self.tail.clear();
        } else {
            self.tail.push(event);
        }
    }

    /// The replay ended: show the rest live. Returns the events of the
    /// step under way to send first; none when it was live already.
    pub(super) fn go_live(&mut self) -> Vec<RemoteEvent> {
        self.shown = Shown::Live;
        std::mem::take(&mut self.tail)
    }
}

/// Whether `message` marks the end of a socket's replay.
pub(super) fn ends_replay(message: &OutboundMessage) -> bool {
    matches!(message, OutboundMessage::Progress(progress) if progress.stage == PROGRESS_REPLAYED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_core_protocol::ProgressMsg;

    fn text(s: &str) -> RemoteEvent {
        RemoteEvent::Text(s.into())
    }

    fn progress(stage: &str) -> OutboundMessage {
        OutboundMessage::Progress(ProgressMsg {
            stage: stage.into(),
            tool_name: None,
            elapsed_ms: None,
            message: None,
            reset_text_bytes: None,
            reset_thinking_bytes: None,
        })
    }

    #[test]
    fn the_tail_keeps_only_the_step_under_way() {
        let mut showing = Showing::new(Shown::Quiet);
        for event in [
            text("first call"),
            RemoteEvent::ModelCallEnd,
            RemoteEvent::ToolStart {
                id: "t1".into(),
                name: "run_command".into(),
            },
            RemoteEvent::ToolResult {
                id: "t1".into(),
                result: "ok".into(),
                is_error: false,
            },
            RemoteEvent::Thinking("hm".into()),
            text("second call"),
        ] {
            showing.keep(event);
        }
        assert_eq!(showing.shown(), Shown::Quiet);
        assert_eq!(
            showing.go_live(),
            [RemoteEvent::Thinking("hm".into()), text("second call")]
        );
        assert_eq!(showing.shown(), Shown::Live);
        assert!(showing.go_live().is_empty(), "sent once");
    }

    #[test]
    fn only_the_replayed_stage_ends_a_replay() {
        assert!(ends_replay(&progress(PROGRESS_REPLAYED)));
        assert!(!ends_replay(&progress("lagged")));
        assert!(!ends_replay(&OutboundMessage::TextDelta(
            aura_core_protocol::TextDelta {
                text: "replayed".into()
            }
        )));
    }
}
