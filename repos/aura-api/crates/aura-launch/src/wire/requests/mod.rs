//! The requests and responses of `/v1/cloud/launches` (README, section 3).

use super::messages::RequestField;
use super::{protocol_supported, CleanupState, LaunchFailure, LaunchState, Phase};
use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

mod token;

pub use token::{NodeToken, NodeTokenHash};

/// `POST /v1/cloud/launches`: start (or find) the launch of one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartRequest {
    pub protocol: u32,
    /// The agent's id: 64 lowercase hex characters.
    pub agent: String,
    /// The install it runs for: 1 to 32 letters, digits and `-`.
    pub install: String,
    /// Chosen by the client; a repeated start with it returns the same launch.
    pub idempotency_key: String,
    /// BLAKE3 of the node token the client sends with each advance.
    pub node_token_hash: NodeTokenHash,
    /// The plan to attach, if any. Its secret comes with each advance.
    #[serde(default)]
    pub plan: Option<PlanChoice>,
}

impl StartRequest {
    /// Check every field, naming the first invalid one. The server answers
    /// it with [`messages::request_invalid`].
    ///
    /// # Errors
    /// The first invalid field.
    pub fn validate(&self) -> Result<(), RequestField> {
        check_protocol(self.protocol)?;
        if !is_hex_id(&self.agent) {
            return Err(RequestField::Agent);
        }
        let install_ok = (1..=32).contains(&self.install.len())
            && self
                .install
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if !install_ok {
            return Err(RequestField::Install);
        }
        if super::Ident::parse(&self.idempotency_key).is_err() {
            return Err(RequestField::IdempotencyKey);
        }
        Ok(())
    }
}

/// `POST /v1/cloud/launches/{id}/advance`: run the next server phases.
/// Its `Debug` shows no secret: the token and plan redact themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvanceRequest {
    pub protocol: u32,
    /// The token whose hash the launch was started with.
    pub node_token: NodeToken,
    /// The plan's access, when the launch was started with a plan.
    #[serde(default)]
    pub plan: Option<PlanAccess>,
}

impl AdvanceRequest {
    /// # Errors
    /// [`RequestField::Protocol`] for an unsupported protocol.
    pub fn validate(&self) -> Result<(), RequestField> {
        check_protocol(self.protocol)
    }
}

/// `POST /v1/cloud/launches/{id}/ready`: the client phases are done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyRequest {
    pub protocol: u32,
    /// The commit the shell probe printed: 40 or 64 lowercase hex.
    pub commit: String,
}

impl ReadyRequest {
    /// # Errors
    /// [`RequestField::Protocol`] or [`RequestField::Commit`].
    pub fn validate(&self) -> Result<(), RequestField> {
        check_protocol(self.protocol)?;
        let hex = self
            .commit
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !(hex && matches!(self.commit.len(), 40 | 64)) {
            return Err(RequestField::Commit);
        }
        Ok(())
    }
}

/// `POST /v1/cloud/launches/{id}/sleep` and `.../wake`: put the launched
/// machine to sleep, or wake it. A wake answers `pending` until the node
/// answers again; the client advances it like a launch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleRequest {
    pub protocol: u32,
}

impl LifecycleRequest {
    /// # Errors
    /// [`RequestField::Protocol`] for an unsupported protocol.
    pub fn validate(&self) -> Result<(), RequestField> {
        check_protocol(self.protocol)
    }
}

/// `POST /v1/cloud/launches/{id}/enroll`: run recovery enrollment again,
/// for a launch this API recorded. The node token binds the enrollment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnrollRequest {
    pub protocol: u32,
    pub node_token: NodeToken,
}

impl EnrollRequest {
    /// # Errors
    /// [`RequestField::Protocol`] for an unsupported protocol.
    pub fn validate(&self) -> Result<(), RequestField> {
        check_protocol(self.protocol)
    }
}

/// `POST /v1/cloud/launches/claim`: give the node of `agent`'s launched
/// machine a new token, when the client no longer holds one the node
/// takes (the app restarted, or the claim ran out). The launch is found
/// by its member; the token the launch started with is not needed, since
/// a restarted client has lost it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimRequest {
    pub protocol: u32,
    /// The agent's id: 64 lowercase hex characters.
    pub agent: String,
    /// The allocation the hub intends to renew. Older clients omit this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_generation: Option<String>,
    /// The new token, drawn by the client; never recorded.
    pub node_token: NodeToken,
}

impl ClaimRequest {
    /// # Errors
    /// An invalid protocol, agent or expected generation.
    pub fn validate(&self) -> Result<(), RequestField> {
        check_protocol(self.protocol)?;
        if !is_hex_id(&self.agent) {
            return Err(RequestField::Agent);
        }
        if self
            .expected_generation
            .as_deref()
            .is_some_and(|id| !is_hex_id(id))
        {
            return Err(RequestField::ExpectedGeneration);
        }
        Ok(())
    }
}

/// Agent ids and allocation generations are 64 lowercase hex characters.
fn is_hex_id(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn check_protocol(protocol: u32) -> Result<(), RequestField> {
    if protocol_supported(protocol) {
        Ok(())
    } else {
        Err(RequestField::Protocol)
    }
}

/// `GET /v1/cloud/launches/capabilities`. A 404 or an older protocol
/// sends the client down the old `/v1/cloud/vms` path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub launch_protocol: u32,
    /// Whether `POST /v1/cloud/launches/claim` is served ([`ClaimRequest`]).
    /// Absent from an API before it, which reads as `false`.
    #[serde(default)]
    pub claim: bool,
}

impl Capabilities {
    /// What this build serves.
    #[must_use]
    pub const fn current() -> Self {
        Self {
            launch_protocol: super::LAUNCH_PROTOCOL,
            claim: true,
        }
    }
}

/// Which plan a launch attaches. No secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanChoice {
    Grok,
    Claude,
    Chatgpt,
}

/// A plan's access, sent with each advance and never recorded.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "provider", rename_all = "lowercase")]
pub enum PlanAccess {
    Grok {
        access_token: String,
    },
    Claude {
        access_token: String,
    },
    Chatgpt {
        access_token: String,
        account_id: String,
    },
}

impl PlanAccess {
    #[must_use]
    pub const fn choice(&self) -> PlanChoice {
        match self {
            Self::Claude { .. } => PlanChoice::Claude,
            Self::Grok { .. } => PlanChoice::Grok,
            Self::Chatgpt { .. } => PlanChoice::Chatgpt,
        }
    }
}

/// Names the provider only: the token never reaches a log.
impl fmt::Debug for PlanAccess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PlanAccess({:?}, ..)", self.choice())
    }
}

/// A launch as the server reports it, after every request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchView {
    pub id: Uuid,
    pub phase: Phase,
    pub state: LaunchState,
    /// Seconds before the next advance, while `pending`.
    #[serde(default)]
    pub retry_after: Option<u32>,
    /// The failure the launch ended or is cleaning up with.
    #[serde(default)]
    pub failure: Option<LaunchFailure>,
    /// What cleanup did or has left, also when no phase failed.
    #[serde(default)]
    pub cleanup: CleanupState,
    /// The machine, once the server phases have made it.
    #[serde(default)]
    pub machine: Option<MachineView>,
}

/// The machine a launch made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineView {
    pub name: String,
    pub ordinal: u32,
    pub status: MachineStatus,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub region: Option<String>,
    /// The claimed node, once `claim` has run.
    #[serde(default)]
    pub node: Option<NodeView>,
    /// The machine's labels as it was made: what the old path checks, and
    /// the client too (`aura.agent`, `aura.generation`, `aura.plan`).
    #[serde(default)]
    pub labels: std::collections::BTreeMap<String, String>,
}

/// A machine's status, as the old `/vms` view names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MachineStatus {
    Running,
    Hibernated,
    Starting,
    #[serde(other)]
    Unknown,
}

/// The node's answer to its claim, as validated by the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeView {
    pub node_id: String,
    pub build: String,
    pub port: u16,
    pub protocol: u32,
    /// The git tools its agents get, as the node named them.
    #[serde(default)]
    pub tools: Vec<String>,
    /// What else the node serves, by name.
    #[serde(default)]
    pub features: Vec<String>,
}

#[cfg(test)]
mod tests;
