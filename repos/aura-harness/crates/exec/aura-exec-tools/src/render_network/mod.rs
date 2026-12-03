//! Render Network: GPU render jobs (Blender Cycles, Octane, Redshift)
//! paid in prepaid Render Credits (1 credit = 1 EUR).
//!
//! Not Render, the hosting service: the integration's id is
//! `render-network`. Design: `docs/render-network-and-vault.md`, phase R1.
//!
//! # Boundaries
//!
//! * **The seam.** Every call to Render goes through [`RenderApi`].
//!   Render's job API is approval-only and its reference isn't public,
//!   so aura ships [`UnpublishedApi`], which can make no call: it sends
//!   nothing and never guesses an endpoint. A client speaking Render's
//!   API plugs in here once Render hands over the reference.
//! * **Token.** One scoped [`AccessToken`], never the OTOY password. It
//!   prints as `AccessToken(***)`, and no error or tool output carries
//!   it.
//! * **Spending.** `create_job` and `approve_frames` are bound by
//!   [`SpendLimits`], checked inside the tools before anything is sent,
//!   so they hold at every approval level, `yolo` included. An unknown
//!   estimate or balance is refused, never guessed. Every job aura
//!   creates is a row in the [`SpendLedger`], which holds the month's
//!   limit; one lock covers the checks and the submit, so two agents
//!   can't both pass the month's limit.
//! * **Watchdog.** A job aura created whose reported cost passes 1.5x
//!   `max_credits_per_job` is cancelled when a tool next reads it. Jobs
//!   made in Render's web app are never cancelled by it.
//! * **Output.** Every result is capped at
//!   [`crate::runpod::MAX_OUTPUT_BYTES`].

mod api;
mod error;
mod estimate;
#[doc(hidden)]
pub mod fake;
mod ledger;
mod limits;
pub mod node;
mod token;
mod tools;
pub mod transfer;
mod unpublished;

#[cfg(test)]
mod tests;

pub use api::{
    Account, ApiCall, FrameRange, FrameSelection, Job, JobRequest, JobState, RenderApi, Renderer,
    Scene, Tier,
};
pub use error::RenderError;
pub use estimate::{Estimate, EstimateSource};
pub use ledger::{
    Clock, FixedClock, LedgerGuard, LedgerRow, SpendLedger, SystemClock, LEDGER_FILE,
};
pub use limits::SpendLimits;
pub use token::{AccessToken, RENDER_NETWORK_TOKEN_ENV};
pub use tools::{RenderOp, RenderSession, ToolKind};
pub use unpublished::UnpublishedApi;
