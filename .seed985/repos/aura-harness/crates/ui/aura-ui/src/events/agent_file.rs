//! A file of any agent's cloud machine, read for a file link in the chat
//! ([`UiEvent::ReadAgentFile`](super::UiEvent::ReadAgentFile), answered by
//! [`UiCommand::AgentFile`](super::UiCommand::AgentFile)).
//!
//! A link may name a file in the checkout of a member other than the
//! agent on screen, so these say whose machine to read; the answer is not
//! addressed to any agent, as the chat that asked may show another's.

/// Read `path` on the cloud machine of `agent_id`, without waking it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AgentFileRequest {
    /// Whose machine (hex id)
    pub agent_id: String,
    /// The file as the link named it: relative to the machine's
    /// workspace, or a path inside it. The app refuses any other.
    pub path: String,
}

/// What [`AgentFileRequest`] read: the request, and the file's text or
/// why it could not be read.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AgentFileText {
    /// Whose machine (hex id), as asked for
    pub agent_id: String,
    /// The file, as asked for
    pub path: String,
    /// Its text, or why it could not be read
    pub text: Result<String, String>,
}
