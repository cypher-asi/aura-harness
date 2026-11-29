//! Agent nodes: one step done by an instance of a permanent agent.

use crate::template::Template;
use serde::{Deserialize, Serialize};

/// How long a node's agent gets by default: 30 minutes.
pub const DEFAULT_TIMEOUT_MS: u64 = 30 * 60 * 1000;
/// The longest a node's agent may be given: 6 hours.
pub const MAX_TIMEOUT_MS: u64 = 6 * 60 * 60 * 1000;
/// Most attempts a node may make.
pub const MAX_ATTEMPTS: u8 = 5;

/// A step of a run, done by a new instance of a permanent agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentNode {
    /// The permanent agent, such as `rust-engineer`
    pub definition: String,
    /// The prompt, with `{{...}}` slots for the ignition and upstream outputs
    pub instructions: Template,
    #[serde(default)]
    pub placement: Placement,
    /// The model; `None` for the session's (or Gate's pick)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub retry: Retry,
}

const fn default_timeout() -> u64 {
    DEFAULT_TIMEOUT_MS
}

/// Where a node's agent runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    /// On a cloud machine.
    #[default]
    Cloud,
    /// On this computer.
    Local,
}

/// How often a failed node is tried again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retry {
    /// Attempts in all, 1 to [`MAX_ATTEMPTS`]; 1 is no retry
    pub max_attempts: u8,
    /// Wait before each retry
    #[serde(default)]
    pub backoff_ms: u64,
}

impl Default for Retry {
    fn default() -> Self {
        Self {
            max_attempts: 1,
            backoff_ms: 0,
        }
    }
}
