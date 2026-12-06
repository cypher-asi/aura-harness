//! Who a `user_message` or `turn_input` is from, on the wire: the hub
//! says, so the node records the prompt with its true sender
//! ([`aura_core_types::PromptOrigin`]). Absent from older hubs and from
//! callers that don't say; the node then records no origin.

use aura_core_types::PromptOrigin;
use serde::{Deserialize, Serialize};

#[cfg(feature = "typescript")]
use ts_rs::TS;

/// Who a message for an agent is from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
#[cfg_attr(feature = "typescript", derive(TS), ts(export))]
pub enum MessageOrigin {
    /// Typed by the signed-in user.
    User,
    /// Another agent's message, relayed by the harness.
    Agent {
        /// The sender's id (hex), when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent_id: Option<String>,
        /// The sender's short code.
        code: String,
        /// The sender's name or role.
        #[serde(default)]
        name: String,
    },
    /// Written by the harness itself.
    Harness,
}

impl From<PromptOrigin> for MessageOrigin {
    fn from(origin: PromptOrigin) -> Self {
        match origin {
            PromptOrigin::User => Self::User,
            PromptOrigin::Agent {
                agent_id,
                code,
                name,
            } => Self::Agent {
                agent_id,
                code,
                name,
            },
            PromptOrigin::Harness => Self::Harness,
        }
    }
}

impl From<MessageOrigin> for PromptOrigin {
    fn from(origin: MessageOrigin) -> Self {
        match origin {
            MessageOrigin::User => Self::User,
            MessageOrigin::Agent {
                agent_id,
                code,
                name,
            } => Self::Agent {
                agent_id,
                code,
                name,
            },
            MessageOrigin::Harness => Self::Harness,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InboundMessage, TurnInput, UserMessage};

    #[test]
    fn origins_convert_both_ways_and_match_the_stored_form() {
        for origin in [
            PromptOrigin::User,
            PromptOrigin::Harness,
            PromptOrigin::agent(Some("ab".into()), "COO7", "coordinator"),
        ] {
            let wire = MessageOrigin::from(origin.clone());
            assert_eq!(
                serde_json::to_value(&wire).unwrap(),
                serde_json::to_value(&origin).unwrap()
            );
            assert_eq!(PromptOrigin::from(wire), origin);
        }
    }

    #[test]
    fn a_message_without_an_origin_still_reads() {
        let old = r#"{"type":"user_message","content":"hi"}"#;
        let InboundMessage::UserMessage(message) = serde_json::from_str(old).unwrap() else {
            panic!("not a user message");
        };
        assert_eq!(message.origin, None);
        let new = InboundMessage::TurnInput(TurnInput {
            content: "x".into(),
            origin: Some(MessageOrigin::Harness),
            stop_commands: false,
        });
        let json = serde_json::to_string(&new).unwrap();
        assert!(json.contains(r#""origin":{"from":"harness"}"#), "{json}");
        let plain = UserMessage {
            content: "hi".into(),
            tool_hints: None,
            attachments: None,
            origin: None,
        };
        let json = serde_json::to_string(&plain).unwrap();
        assert!(!json.contains("origin"), "{json}");
    }
}
