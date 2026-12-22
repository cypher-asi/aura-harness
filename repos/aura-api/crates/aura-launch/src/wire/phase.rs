//! Where a launch is ([`Phase`]) and how it stands ([`LaunchState`]).

use serde::{Deserialize, Serialize};
use std::fmt;

/// A launch phase (`docs/cloud-boot/phases.md`). Server phases run in
/// aura-api, client phases in the desktop hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Authorize,
    Preflight,
    Reserve,
    Create,
    Boot,
    Node,
    Plans,
    Claim,
    Secure,
    Register,
    Sync,
    Probe,
    Sleep,
    Wake,
    Cleanup,
    /// The agent's first turn, where model access is checked (not launch).
    FirstTurn,
    /// A phase newer than this build.
    #[serde(other)]
    Unknown,
}

impl Phase {
    /// Every phase this build knows, in launch order.
    pub const ALL: [Self; 16] = [
        Self::Authorize,
        Self::Preflight,
        Self::Reserve,
        Self::Create,
        Self::Boot,
        Self::Node,
        Self::Plans,
        Self::Claim,
        Self::Secure,
        Self::Register,
        Self::Sync,
        Self::Probe,
        Self::Sleep,
        Self::Wake,
        Self::Cleanup,
        Self::FirstTurn,
    ];

    /// The name on the wire and in messages.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Authorize => "authorize",
            Self::Preflight => "preflight",
            Self::Reserve => "reserve",
            Self::Create => "create",
            Self::Boot => "boot",
            Self::Node => "node",
            Self::Plans => "plans",
            Self::Claim => "claim",
            Self::Secure => "secure",
            Self::Register => "register",
            Self::Sync => "sync",
            Self::Probe => "probe",
            Self::Sleep => "sleep",
            Self::Wake => "wake",
            Self::Cleanup => "cleanup",
            Self::FirstTurn => "first_turn",
            Self::Unknown => "unknown",
        }
    }
}

impl Phase {
    /// What the phase is called in a failure's first words (`Cloud node
    /// claim failed ...`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Authorize => "authorization",
            Self::Preflight => "preflight",
            Self::Reserve => "reservation",
            Self::Create => "VM creation",
            Self::Boot => "VM boot",
            Self::Node => "node start",
            Self::Plans => "plan setup",
            Self::Claim => "node claim",
            Self::Secure => "VM securing",
            Self::Register => "registration",
            Self::Sync => "workspace sync",
            Self::Probe => "shell check",
            Self::Sleep => "sleep",
            Self::Wake => "wake",
            Self::Cleanup => "cleanup",
            Self::FirstTurn => "model selection",
            Self::Unknown => "launch",
        }
    }
}

impl fmt::Display for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How a launch stands, recorded with its phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchState {
    /// A phase is running or ready to run.
    Running,
    /// Waiting on the provider; advance again after `retry_after`.
    Pending,
    /// The server phases are done; the client phases run next.
    ReadyServer,
    /// The node holds the workspace and has run a shell command.
    Ready,
    Sleeping,
    /// Cleanup has work left and is retried.
    CleanupPending,
    /// A reservation or VM existed and both are confirmed gone.
    Failed,
    /// Nothing was created or reserved.
    Refused,
    /// A state newer than this build.
    #[serde(other)]
    Unknown,
}

impl LaunchState {
    /// Whether the launch has ended and will not change again.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Failed | Self::Refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_names_match_the_wire() {
        for phase in Phase::ALL {
            let json = serde_json::to_value(phase).unwrap();
            assert_eq!(json, phase.as_str(), "{phase:?}");
            assert_eq!(serde_json::from_value::<Phase>(json).unwrap(), phase);
        }
    }

    #[test]
    fn unknown_phase_and_state_parse() {
        let phase: Phase = serde_json::from_str("\"teleport\"").unwrap();
        let state: LaunchState = serde_json::from_str("\"levitating\"").unwrap();
        assert_eq!((phase, state), (Phase::Unknown, LaunchState::Unknown));
    }

    #[test]
    fn only_failed_and_refused_are_terminal() {
        assert!(LaunchState::Failed.is_terminal());
        assert!(LaunchState::Refused.is_terminal());
        assert!(!LaunchState::CleanupPending.is_terminal());
        assert!(!LaunchState::Ready.is_terminal());
    }
}
