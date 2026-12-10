//! A status line too long for its row, sent to be shortened
//! ([`super::UiEvent::CondenseNow`]).

/// A working agent's status line for one step, longer than its row.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CondenseRequest {
    /// Agent the line is about (hex id)
    pub agent_id: String,
    /// The tool use id the line names
    pub step: String,
    /// The whole line, before the row cuts it
    pub text: String,
}
