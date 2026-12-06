//! Text sent into a cloud agent's turn under way
//! ([`CloudHub::send_into_turn`]). It waits on the turn's channel while no
//! socket follows the turn, and the socket that does writes it to the
//! turn's chat run, whose agent loop takes it before its next model call.
//! Text the turn never took is missing from the conversation its end
//! copies here. It goes with who it is from, so the node records it with
//! its true sender.

use aura_core_protocol::cloud::TURN_INPUT;
use aura_core_protocol::{InboundMessage, TurnInput};
use aura_core_types::{AgentId, PromptOrigin};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::CloudHub;

/// Text sent into a turn, and who it is from.
pub(super) type TurnText = (String, Option<PromptOrigin>);

/// The chat run an agent's turn is streamed from, and where text for the
/// turn goes.
pub(super) struct StreamedRun {
    pub(super) run: String,
    pub(super) input: mpsc::UnboundedSender<TurnText>,
}

impl CloudHub {
    /// Send `text` from `origin` into `agent`'s turn under way. Returns
    /// `false` when its node doesn't take input during a turn
    /// ([`TURN_INPUT`]) or no turn of it is streamed here: the caller keeps
    /// it for a turn of its own.
    #[must_use]
    pub fn send_into_turn(
        &self,
        agent: AgentId,
        text: String,
        origin: Option<PromptOrigin>,
    ) -> bool {
        let hex = agent.to_hex();
        if !self.fleet.node_has(&hex, TURN_INPUT) {
            return false;
        }
        self.streaming
            .lock()
            .get(&hex)
            .is_some_and(|streamed| streamed.input.send((text, origin)).is_ok())
    }
}

/// The frame that gives a chat run's turn `text` from `origin`.
pub(super) fn input_frame((text, origin): TurnText) -> Message {
    let frame = InboundMessage::TurnInput(TurnInput {
        content: text,
        origin: origin.map(Into::into),
    });
    Message::Text(serde_json::to_string(&frame).unwrap_or_default().into())
}
