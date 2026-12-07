//! Requests observed at the fixture provider, before it scripts a response.

use super::*;

/// One model request a kernel of the fixture sent, as its provider got
/// it.
#[derive(Clone, Debug)]
pub(super) struct Sent {
    /// The agent whose kernel sent it
    pub(super) agent: AgentId,
    pub(super) model: String,
    pub(super) auxiliary: bool,
    pub(super) history: Vec<String>,
    /// Its system prompt, which tells Gate's calls from the work
    pub(super) system: String,
    /// Its prompt-cache scope
    pub(super) cache_salt: Option<String>,
    /// The text of its last message, what the model was last told
    pub(super) said: String,
}

/// The requests the fixture's kernels sent, oldest first.
pub(super) type SentLog = Arc<std::sync::Mutex<Vec<Sent>>>;

impl Sent {
    pub(super) fn capture(agent: AgentId, request: &ModelRequest) -> Self {
        Self {
            agent,
            model: request.model.as_str().to_string(),
            auxiliary: request.metadata.kind == Some(aura_model::ModelRequestKind::Auxiliary),
            history: request
                .messages
                .iter()
                .map(aura_model::Message::text_content)
                .collect(),
            system: request.system.clone(),
            cache_salt: request.cache_salt.clone(),
            said: request
                .messages
                .last()
                .map(aura_model::Message::text_content)
                .unwrap_or_default(),
        }
    }
}
