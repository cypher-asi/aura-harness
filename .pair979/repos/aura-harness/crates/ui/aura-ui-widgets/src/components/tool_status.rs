//! How a tool call stands: running, done, failed or denied.

use serde::{Deserialize, Serialize};

/// Tool execution status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ToolStatus {
    /// Tool is executing
    #[default]
    Running,
    /// Tool completed successfully
    Success,
    /// Tool failed
    Error,
    /// Tool was denied
    Denied,
}
