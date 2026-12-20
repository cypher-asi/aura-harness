//! Authenticated managed workspace operations. Neither paths nor remotes cross this boundary.
use aura_exec_tools::git_tool::checkpoint::Report;
use serde::{Deserialize, Serialize};

/// POST with the assigned node's bearer token.
pub const WORK_PATH: &str = "/v1/workspace/work";
/// Larger responses cannot attest to a clean or saved workspace.
pub const MAX_REPLY: usize = 512 * 1024;
/// Operation on the node's own assigned member. The hub asks for an
/// inspection and a restore; it saves a member's work itself
/// (`hub/checkpoint/carried.rs`) and never sends `Checkpoint`, which a
/// node can only carry out on a host with a recovery broker.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkRequest {
    Inspect { member: String },
    Checkpoint { member: String, max_mb: u64 },
    Restore { member: String },
}

/// Only a complete inspection can establish cleanliness.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkReply {
    Inspection {
        uncommitted: Vec<String>,
        unpushed: Vec<String>,
    },
    Recovery {
        report: Report,
    },
}
