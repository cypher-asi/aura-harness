//! Session controls that act on the conversation selected by a device.
#[derive(Debug, Clone)]
pub enum SessionAction {
    /// Start an empty conversation.
    New,
    /// Send a prompt after the target agent has entered plan mode.
    Plan(String, Vec<super::Attachment>),
    /// Select a model by its registry id.
    Model(String),
    /// Override model thinking, or restore automatic selection.
    Thinking(Option<String>),
}
