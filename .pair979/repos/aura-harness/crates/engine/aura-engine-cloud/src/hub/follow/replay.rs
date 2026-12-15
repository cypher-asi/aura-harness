//! Where a socket attached to a run again stops replaying and goes live.
//!
//! A socket attached to a chat run first replays what the run sent
//! before, some of which the chat may show already. While it replays,
//! the socket is [`Shown::Quiet`]: the chat is shown from the record as
//! the hub copies it. The replay ends at the node's marker
//! ([`aura_core_protocol::PROGRESS_REPLAYED`]) or, from a node built
//! before the marker, once the socket has sent nothing for
//! [`REPLAY_SETTLE`] or has been open [`REPLAY_LONGEST`]
//! ([`settles_at`]): a node writes the whole replay at once, as soon as
//! the socket attaches, and a model that streams keeps the socket from
//! ever going quiet. There the socket goes [`Shown::Live`]: the
//! record is copied, the chat shown from it ([`RemoteEvent::CaughtUp`]),
//! then the replayed events of the step under way, which the record
//! doesn't hold yet, and what follows.
//!
//! ## Invariants
//!
//! - The seam between record and stream is the last step boundary: the
//!   end of a model call or of a tool call, which is when the node
//!   commits what the step made. Events before it are in the record.
//! - Whichever of the marker and the quiet comes first ends the replay;
//!   the other then changes nothing. Live events that came before it
//!   belong to the step under way, so they are shown, once.
//! - No socket stays quiet through a turn: one from a node with no
//!   marker used to show nothing of its turn but copies of its record
//!   (a long thought not at all) until the turn ended.

use aura_core_protocol::{OutboundMessage, PROGRESS_REPLAYED};

use std::time::Duration;

use tokio::time::Instant;

use super::{RemoteEvent, Shown};

/// How long a replaying socket may send nothing before its replay counts
/// as over, from a node that doesn't mark where it ends.
pub(super) const REPLAY_SETTLE: Duration = Duration::from_millis(500);

/// How long after it opened a socket's replay counts as over at the
/// latest, from a node that doesn't mark where it ends: its turn may
/// stream without a pause.
pub(super) const REPLAY_LONGEST: Duration = Duration::from_secs(3);

/// When the replay of a socket that `opened` then, its last frame come
/// at `heard`, counts as over unless the node marks it first.
pub(super) fn settles_at(opened: Instant, heard: Instant) -> Instant {
    (heard + REPLAY_SETTLE).min(opened + REPLAY_LONGEST)
}

/// What ended a socket's replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CaughtUpBy {
    /// The node's marker.
    Marker,
    /// [`REPLAY_SETTLE`] without a frame.
    Quiet,
}

impl CaughtUpBy {
    /// How the log names it.
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Marker => "marker",
            Self::Quiet => "quiet",
        }
    }
}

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
    /// tail afresh, since the record holds what came before it. A model
    /// call's usage is dropped: it may have been counted before the
    /// socket dropped, and the copy at the turn's end has it.
    pub(super) fn keep(&mut self, event: RemoteEvent) {
        if matches!(event, RemoteEvent::ModelCall(_)) {
            return;
        }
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
            RemoteEvent::ModelCall(aura_agent::ModelCallNotice::default()),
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
    fn a_replay_with_no_marker_ends_when_it_goes_quiet_or_has_had_its_time() {
        let opened = Instant::now();
        assert_eq!(settles_at(opened, opened), opened + REPLAY_SETTLE);
        let heard = opened + Duration::from_millis(1_200);
        assert_eq!(settles_at(opened, heard), heard + REPLAY_SETTLE);
        // A turn that streams on without a pause.
        let streaming = opened + REPLAY_LONGEST - Duration::from_millis(100);
        assert_eq!(settles_at(opened, streaming), opened + REPLAY_LONGEST);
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
