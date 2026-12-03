//! How a message to a busy agent reaches it ([`DeliveryMode`]).

use serde::{Deserialize, Serialize};

/// How a message reaches an agent whose turn is running. An agent that is
/// not working starts on the message at once, whatever the mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryMode {
    /// Stop the running turn and start the next one on the message
    Interrupt,
    /// Add the message to the running turn at its next safe point, before
    /// its next model call
    Inject,
    /// Wait in the agent's queue until its running turn ends
    Queue,
}

impl DeliveryMode {
    /// The word the tools take for it: `interrupt`, `inject` or `queue`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Interrupt => "interrupt",
            Self::Inject => "inject",
            Self::Queue => "queue",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_read_and_write_as_lowercase_words() {
        for mode in [
            DeliveryMode::Interrupt,
            DeliveryMode::Inject,
            DeliveryMode::Queue,
        ] {
            let json = serde_json::to_value(mode).unwrap();
            assert_eq!(json, serde_json::json!(mode.as_str()));
            let back: DeliveryMode = serde_json::from_value(json).unwrap();
            assert_eq!(back, mode);
        }
        assert!(serde_json::from_value::<DeliveryMode>(serde_json::json!("later")).is_err());
    }
}
