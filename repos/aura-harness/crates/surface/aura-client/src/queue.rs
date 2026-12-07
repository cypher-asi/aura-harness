//! Controls for a message waiting in an agent's input queue.
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum QueueChange {
    Send,
    Remove,
    Move { index: usize },
    Edit { text: String },
}
