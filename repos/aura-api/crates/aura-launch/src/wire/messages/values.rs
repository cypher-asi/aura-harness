//! The typed, safe values message templates are filled with. Each is an
//! enum with a fixed text or a validated [`Ident`]; none carries free text.

use crate::wire::Ident;
use std::fmt;

/// A boxd operation launch makes, named as boxd's API names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderOp {
    GetVm,
    ListVms,
    CreateVm,
    StartVm,
    HibernateVm,
    DestroyVm,
    Exec,
    SetProxyPort,
    SetBrowserChallenge,
    RetainVm,
    PutSecret,
    AttachSecret,
    DeleteSecret,
    GetSnapshot,
    /// Recovery enrollment of a launched machine (`secure`).
    EnrollRecovery,
}

impl ProviderOp {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GetVm => "GetVm",
            Self::ListVms => "ListVms",
            Self::CreateVm => "CreateVm",
            Self::StartVm => "StartVm",
            Self::HibernateVm => "HibernateVm",
            Self::DestroyVm => "DestroyVm",
            Self::Exec => "Exec",
            Self::SetProxyPort => "SetProxyPort",
            Self::SetBrowserChallenge => "SetBrowserChallenge",
            Self::RetainVm => "RetainVm",
            Self::PutSecret => "PutSecret",
            Self::AttachSecret => "AttachSecret",
            Self::DeleteSecret => "DeleteSecret",
            Self::GetSnapshot => "GetSnapshot",
            Self::EnrollRecovery => "EnrollRecovery",
        }
    }
}

/// A provider's refusal, by its gRPC status code name only. The status
/// message is provider text and never shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderStatus {
    PermissionDenied,
    Unauthenticated,
    ResourceExhausted,
    InvalidArgument,
    FailedPrecondition,
    NotFound,
    AlreadyExists,
    Internal,
    /// Any other status.
    Other,
}

impl ProviderStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PermissionDenied => "PermissionDenied",
            Self::Unauthenticated => "Unauthenticated",
            Self::ResourceExhausted => "ResourceExhausted",
            Self::InvalidArgument => "InvalidArgument",
            Self::FailedPrecondition => "FailedPrecondition",
            Self::NotFound => "NotFound",
            Self::AlreadyExists => "AlreadyExists",
            Self::Internal => "Internal",
            Self::Other => "an unexpected status",
        }
    }
}

/// Why a provider call did not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderFault {
    /// No answer within this many seconds.
    Timeout { seconds: u32 },
    /// The connection failed or boxd answered Unavailable.
    Unreachable,
}

/// Which authorization rule refused a launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessRule {
    /// No cloud VM slot grant, and not a writer of the linked project.
    NoGrantNotWriter,
    /// No cloud VM slot grant, and no linked GitHub account to check
    /// project access with.
    NoGithubLink,
}

/// A launch prerequisite the server found missing at preflight.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Prerequisite {
    /// The database schema is older than launch needs.
    Schema { found: u32, needed: u32 },
    /// No cloud release has been published (`POST /v1/cloud/images`).
    NoRelease,
    /// The release snapshot is still being built.
    SnapshotBuilding { snapshot: Ident },
    /// This API has no cloud VM configuration (boxd key, origin).
    CloudNotConfigured,
    /// The API's boxd key could not read the account's VMs.
    ProviderReach {
        op: ProviderOp,
        status: ProviderStatus,
        vm: Ident,
    },
}

/// A request field that failed validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RequestField {
    Agent,
    Install,
    Protocol,
    IdempotencyKey,
    NodeToken,
    NodeTokenHash,
    Plan,
    Commit,
    /// The owner the old `/vms` select pinned (old path only).
    Owner,
    /// The VM name the old `/vms` select pinned (old path only).
    Name,
    /// The agent and install together, as the old path checks them.
    Member,
    /// The request body as a whole: not JSON of the expected shape.
    Body,
}

impl RequestField {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Install => "install",
            Self::Protocol => "protocol",
            Self::IdempotencyKey => "idempotency_key",
            Self::NodeToken => "node_token",
            Self::NodeTokenHash => "node_token_hash",
            Self::Plan => "plan",
            Self::Commit => "commit",
            Self::Owner => "owner",
            Self::Name => "name",
            Self::Member => "agent and install",
            Self::Body => "body",
        }
    }
}

/// A machine's state as a message names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MachineState {
    Running,
    Sleeping,
    Starting,
    Stopped,
    Unknown,
}

impl fmt::Display for MachineState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Running => "running",
            Self::Sleeping => "sleeping",
            Self::Starting => "starting",
            Self::Stopped => "stopped",
            Self::Unknown => "in an unknown state",
        })
    }
}

/// One occupied machine name, for `CAPACITY_EXHAUSTED`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Occupant {
    pub ordinal: u32,
    pub vm: Ident,
    pub by: Occupier,
}

/// What holds an occupied slot.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Occupier {
    /// A placed member's VM.
    Member { member: Ident, state: MachineState },
    /// A VM at boxd with no reservation, left by an interrupted launch.
    ProviderOnly,
    /// Another launch that has not finished.
    Launching { member: Ident },
    /// A machine reserved before members were recorded.
    Unassigned { state: MachineState },
}

/// Why a claim command brought back no receipt to check. Each is told
/// apart for the user: a command that failed is the node refusing the
/// claim (or its CLI its arguments), not a receipt that differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoReceipt {
    /// The command exited with this status. Its output is never kept.
    CommandFailed { exit_code: i32 },
    /// It succeeded and printed nothing.
    Empty,
    /// It printed more than a receipt holds.
    Oversized,
    /// What it printed is not a receipt.
    Undecodable,
}

/// A node claim field that differed from what the launch expected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClaimField {
    NodeId,
    Build,
    Protocol,
    Port,
    Sealed,
    Tools,
    Features,
}

impl ClaimField {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NodeId => "node_id",
            Self::Build => "build",
            Self::Protocol => "protocol",
            Self::Port => "port",
            Self::Sealed => "sealed",
            Self::Tools => "tools",
            Self::Features => "features",
        }
    }
}

/// A sub-step of `secure`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecureStep {
    PortPin,
    Challenge,
    Retain,
    RecoveryEnrollment,
}

impl SecureStep {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PortPin => "pinning the proxy port",
            Self::Challenge => "turning off the browser challenge",
            Self::Retain => "retaining the instance",
            Self::RecoveryEnrollment => "enrolling recovery",
        }
    }
}

/// A step of the client's workspace sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SyncStep {
    Upload,
    Unpack,
    Checkout,
    Import,
}

impl SyncStep {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Upload => "uploading the history bundle",
            Self::Unpack => "unpacking the history bundle",
            Self::Checkout => "checking out the agent's branch",
            Self::Import => "importing the agent's record",
        }
    }
}

/// What a pending cleanup still has to undo.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Remaining {
    /// The VM is not yet confirmed destroyed.
    Vm(Ident),
    /// The `account_vms` reservation is not yet released.
    Reservation,
    /// The plan secret is not yet removed.
    PlanSecret,
}

impl fmt::Display for Remaining {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vm(vm) => write!(f, "VM `{vm}` still exists"),
            Self::Reservation => f.write_str("reservation not yet released"),
            Self::PlanSecret => f.write_str("plan secret not yet removed"),
        }
    }
}
