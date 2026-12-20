//! Wire types between the hub (the local app) and the aura nodes running
//! on cloud machines, and between those nodes.
//!
//! - [`mesh`]: frames on the long-lived `WS /v1/mesh` socket (mail,
//!   directory, record-commit hints, host stats).
//! - [`sync`]: bodies of the `/v1/sync/*`, `/v1/node/*` and
//!   `/v1/workspace/patch` calls the hub makes to move an agent's
//!   single writer and pull its work back.
//! - [`skills`]: the skill folders the hub sends a node, so the node
//!   serves `load_skill` for the agent's skills.
//! - [`integration`]: integration tools a cloud agent calls through the
//!   hub (C2), and the limits on their calls.
//! - [`ship_home`]: a node asking its hub to publish a branch its agent
//!   shipped where there is no `origin`.
//! - [`host`]: what `GET /v1/host` reports about the machine a node runs
//!   on, also used for this machine in the HOST tab.
//!
//! These are internal to the harness (hub and nodes run the same
//! binary), so they carry no TypeScript bindings. Every enum is tagged
//! with `type` so unknown frames from a newer node are skipped rather
//! than misread ([`mesh::MeshFrame::Unknown`]).

pub mod host;
pub mod integration;
pub mod mesh;
pub mod preview;
pub mod ship_home;
pub mod skills;
pub mod sync;

pub use host::{HostAddress, HostStats, SnapshotOrigin};
pub use integration::{
    HubTool, IntegrationCall, IntegrationResult, NodeTransfer, INTEGRATION_CALLS_SINCE,
    MAX_CALL_ARGS_BYTES, MAX_CALL_RESULT_BYTES,
};
pub use mesh::{
    MeshAgent, MeshFrame, MeshMail, MeshMailKind, MeshPeer, MeshProcess, MeshSpawnDone,
    MESH_PROCESS_AGENT, MESH_PROTOCOL,
};
pub use preview::{MeshPreview, PreviewRoute, PREVIEW_TOKEN_PARAM};
pub use ship_home::{
    ShipHome, ShippedHome, TargetHome, TargetSent, SHIP_HOME_CALL, SHIP_HOME_SECS,
    TARGET_HOME_CALL, TARGET_HOME_SECS,
};
pub use skills::{SkillBundle, SkillFile, SkillFolder, SkillsSynced};
pub use sync::{
    GitClaim, NodeClaim, NodeClaimed, NodeRole, PlanTemplate, RecordPage, SealResponse,
    SessionSaved, SessionStarted, SyncImport, SyncImported, TracePage, UploadPart, UploadProgress,
    VaultEnv, WorkspacePatch, NODE_PROTOCOL, PLACEHOLDER_PREFIX, SHIP_TOOL, TURN_INPUT,
    UPLOAD_PARTS, UPLOAD_PART_BYTES, UPLOAD_PART_PATH,
};
