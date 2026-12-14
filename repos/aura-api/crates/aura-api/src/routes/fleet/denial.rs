//! Only fieldless categories may cross into operator logs. Never inherit request spans.
use super::Error;

#[derive(Debug)]
pub(super) enum Denial {
    AccountMissing,
    AgentMissing,
    AlreadyBound,
    BoundVersionMissing,
    ChannelDisabled,
    ConflictingPins,
    DuplicateRunnerBinding,
    EnsureUnsupported,
    FixedReleaseUnavailable,
    HolderCollision,
    InvalidAgent,
    InvalidAgentBinding,
    InvalidGithubLink,
    InvalidPin,
    NoEligibleGrant,
    NoGrantsForPin,
    NoMatchingFreeGrant,
    OwnerMismatch,
    PoolMissing,
    PublisherMismatch,
    PublisherDomainInvalid,
    ReceiptInvalid,
    ReceiptMissing,
    ReceiptStoreMissing,
    StaticCatalogConfigured,
    StaticCatalogInvalid,
    StaticInputsMissing,
    StaticReleaseMissing,
    StaticSlotsMissing,
}

impl Denial {
    pub(super) fn refuse(self) -> Error {
        tracing::warn!(parent: None, reason = ?self, "managed fleet enrollment refused");
        Error::Fleet
    }
}
