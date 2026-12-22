//! [`Code`]: the stable, machine-readable cause of a launch failure.

use super::Party;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// Why a launch failed (`docs/cloud-boot/errors.md`, "Codes"). Codes are
/// added, never renamed or reused; removing one bumps the protocol.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Code {
    SignInRequired,
    AccessDenied,
    AccessUnavailable,
    ServiceNotReady,
    RequestInvalid,
    MemberAlreadyPlaced,
    CapacityExhausted,
    SlotContended,
    SlotConflict,
    ProviderRefused,
    ProviderUnavailable,
    BootTimeout,
    NodeStartFailed,
    ReleaseMismatch,
    PlanSetupFailed,
    NodeTokenMismatch,
    ClaimRejected,
    NodeUnreachable,
    SecureFailed,
    HubStateConflict,
    WorkspaceSyncFailed,
    ShellProbeFailed,
    CleanupPending,
    ApiUnreachable,
    UpdateApp,
    ModelAccess,
    LaunchNotFound,
    /// A code newer than this build, kept as sent so it can be logged.
    Other(String),
}

impl Code {
    /// Every code this build knows.
    pub const ALL: &'static [Self] = &[
        Self::SignInRequired,
        Self::AccessDenied,
        Self::AccessUnavailable,
        Self::ServiceNotReady,
        Self::RequestInvalid,
        Self::MemberAlreadyPlaced,
        Self::CapacityExhausted,
        Self::SlotContended,
        Self::SlotConflict,
        Self::ProviderRefused,
        Self::ProviderUnavailable,
        Self::BootTimeout,
        Self::NodeStartFailed,
        Self::ReleaseMismatch,
        Self::PlanSetupFailed,
        Self::NodeTokenMismatch,
        Self::ClaimRejected,
        Self::NodeUnreachable,
        Self::SecureFailed,
        Self::HubStateConflict,
        Self::WorkspaceSyncFailed,
        Self::ShellProbeFailed,
        Self::CleanupPending,
        Self::ApiUnreachable,
        Self::UpdateApp,
        Self::ModelAccess,
        Self::LaunchNotFound,
    ];

    /// The code on the wire.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::SignInRequired => "SIGN_IN_REQUIRED",
            Self::AccessDenied => "ACCESS_DENIED",
            Self::AccessUnavailable => "ACCESS_UNAVAILABLE",
            Self::ServiceNotReady => "SERVICE_NOT_READY",
            Self::RequestInvalid => "REQUEST_INVALID",
            Self::MemberAlreadyPlaced => "MEMBER_ALREADY_PLACED",
            Self::CapacityExhausted => "CAPACITY_EXHAUSTED",
            Self::SlotContended => "SLOT_CONTENDED",
            Self::SlotConflict => "SLOT_CONFLICT",
            Self::ProviderRefused => "PROVIDER_REFUSED",
            Self::ProviderUnavailable => "PROVIDER_UNAVAILABLE",
            Self::BootTimeout => "BOOT_TIMEOUT",
            Self::NodeStartFailed => "NODE_START_FAILED",
            Self::ReleaseMismatch => "RELEASE_MISMATCH",
            Self::PlanSetupFailed => "PLAN_SETUP_FAILED",
            Self::NodeTokenMismatch => "NODE_TOKEN_MISMATCH",
            Self::ClaimRejected => "CLAIM_REJECTED",
            Self::NodeUnreachable => "NODE_UNREACHABLE",
            Self::SecureFailed => "SECURE_FAILED",
            Self::HubStateConflict => "HUB_STATE_CONFLICT",
            Self::WorkspaceSyncFailed => "WORKSPACE_SYNC_FAILED",
            Self::ShellProbeFailed => "SHELL_PROBE_FAILED",
            Self::CleanupPending => "CLEANUP_PENDING",
            Self::ApiUnreachable => "API_UNREACHABLE",
            Self::UpdateApp => "UPDATE_APP",
            Self::ModelAccess => "MODEL_ACCESS",
            Self::LaunchNotFound => "LAUNCH_NOT_FOUND",
            Self::Other(code) => code,
        }
    }

    /// The code named `text`; an unknown one is kept as [`Code::Other`].
    #[must_use]
    pub fn parse(text: &str) -> Self {
        Self::ALL
            .iter()
            .find(|code| code.as_str() == text)
            .cloned()
            .unwrap_or_else(|| Self::Other(text.to_owned()))
    }

    /// Who stops a request with this code, unless its failure names
    /// another ([`super::LaunchFailure::by`]).
    #[must_use]
    pub const fn party(&self) -> Party {
        match self {
            Self::SignInRequired
            | Self::AccessDenied
            | Self::AccessUnavailable
            | Self::ServiceNotReady
            | Self::RequestInvalid
            | Self::MemberAlreadyPlaced
            | Self::CapacityExhausted
            | Self::SlotContended
            | Self::SlotConflict
            | Self::PlanSetupFailed
            | Self::NodeTokenMismatch
            | Self::CleanupPending
            | Self::ApiUnreachable
            | Self::UpdateApp
            | Self::LaunchNotFound => Party::Api,
            Self::ProviderRefused
            | Self::ProviderUnavailable
            | Self::BootTimeout
            | Self::SecureFailed => Party::Boxd,
            Self::NodeStartFailed
            | Self::ReleaseMismatch
            | Self::ClaimRejected
            | Self::NodeUnreachable
            | Self::WorkspaceSyncFailed
            | Self::ShellProbeFailed => Party::Node,
            Self::HubStateConflict => Party::App,
            // A model request can be stopped by any of them; its failure
            // says which, and one that does not is not guessed.
            Self::ModelAccess | Self::Other(_) => Party::Unknown,
        }
    }

    /// Whether this build knows the code.
    #[must_use]
    pub const fn is_known(&self) -> bool {
        !matches!(self, Self::Other(_))
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for Code {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Code {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(Self::parse(&text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_code_round_trips_through_its_text() {
        for code in Code::ALL {
            assert_eq!(&Code::parse(code.as_str()), code);
            let json = serde_json::to_string(code).unwrap();
            assert_eq!(&serde_json::from_str::<Code>(&json).unwrap(), code);
        }
    }

    #[test]
    fn codes_are_unique_screaming_snake_case() {
        let mut seen = HashSet::new();
        for code in Code::ALL {
            let text = code.as_str();
            assert!(seen.insert(text), "{text} listed twice");
            assert!(text.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'));
        }
        assert_eq!(seen.len(), 27);
    }

    #[test]
    fn an_unknown_code_is_kept_as_sent() {
        let code: Code = serde_json::from_str("\"QUANTUM_FLUX\"").unwrap();
        assert_eq!(code, Code::Other("QUANTUM_FLUX".into()));
        assert!(!code.is_known());
        assert_eq!(serde_json::to_string(&code).unwrap(), "\"QUANTUM_FLUX\"");
    }
}
