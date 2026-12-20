//! A cloud machine's setup for its project, as its node reports it.
//!
//! A project says what a machine needs to build it in a script of its
//! own, [`SETUP_SCRIPT`] (system packages, a toolchain). A managed
//! machine's node runs it once, after the hub seeded its workspace, and
//! answers how that went on [`SETUP_PATH`]; the hub's placement waits
//! there for it (`hub/place/managed/setup.rs`).
//!
//! # Invariants
//!
//! - The setup's outcome never fails a placement: a machine whose setup
//!   failed runs its agent as before, without the tools.
//! - The answer carries the end of the script's own output and nothing
//!   of the node's.

use serde::{Deserialize, Serialize};

/// The node route that answers a [`WorkspaceSetup`].
pub const SETUP_PATH: &str = "/v1/workspace/setup";
/// The project's setup script, from the top of its repository.
pub const SETUP_SCRIPT: &str = ".aura/cloud-setup.sh";
/// The most of the script's output an answer carries, from its end.
pub const SETUP_LOG_TAIL: u64 = 2 * 1024;

/// How far a machine's setup has got.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupState {
    /// Nothing to run: no workspace yet, or a project without the script
    #[default]
    None,
    /// The script is running
    Running,
    /// The script ended well
    Done,
    /// The script failed, ran too long, or was cut off by a node restart
    Failed,
}

/// A machine's setup, as [`SETUP_PATH`] answers it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSetup {
    /// How far it has got
    pub state: SetupState,
    /// How long it ran, once it ended
    #[serde(default)]
    pub secs: u64,
    /// Why it failed, in one line
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The end of the script's output
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub log: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_round_trips_and_an_older_answer_reads_with_defaults() {
        let failed = WorkspaceSetup {
            state: SetupState::Failed,
            secs: 12,
            reason: Some("ended with exit 1".to_string()),
            log: "E: no such package".to_string(),
        };
        let json = serde_json::to_string(&failed).expect("json");
        assert!(json.contains(r#""state":"failed""#), "{json}");
        assert_eq!(
            serde_json::from_str::<WorkspaceSetup>(&json).expect("back"),
            failed
        );
        let bare: WorkspaceSetup = serde_json::from_str(r#"{"state":"none"}"#).expect("bare");
        assert_eq!(bare, WorkspaceSetup::default());
    }
}
