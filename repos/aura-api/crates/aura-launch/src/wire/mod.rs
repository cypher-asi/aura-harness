//! The launch wire: what aura-api and the client send each other.
//!
//! Every failure is one [`LaunchFailure`], built where it happens from a
//! template in [`messages`] and shown by the client verbatim.

mod code;
mod failure;
pub mod messages;
mod party;
mod phase;
mod requests;
mod safe;

pub use code::Code;
pub use failure::{CleanupState, ErrorBody, LaunchFailure, Next};
pub use party::Party;
pub use phase::{LaunchState, Phase};
pub use requests::{
    AdvanceRequest, Capabilities, ClaimRequest, EnrollRequest, LaunchView, LifecycleRequest,
    MachineStatus, MachineView, NodeToken, NodeTokenHash, NodeView, PlanAccess, PlanChoice,
    ReadyRequest, StartRequest,
};
pub use safe::{Ident, MaskedTail, WireError};

/// The launch protocol this build speaks, sent in every request and
/// answered by `GET /v1/cloud/launches/capabilities`.
pub const LAUNCH_PROTOCOL: u32 = 1;

/// The oldest protocol the server accepts: the current one and the one
/// before it (README, section 5).
pub const MIN_PROTOCOL: u32 = 1;

/// Whether a request's `protocol` is one the server accepts.
#[must_use]
pub fn protocol_supported(protocol: u32) -> bool {
    (MIN_PROTOCOL..=LAUNCH_PROTOCOL).contains(&protocol)
}
