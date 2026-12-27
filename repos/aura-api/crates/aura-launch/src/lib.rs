//! Cloud VM launch, shared by aura-api and the Aura client.
//!
//! The design is `repos/aura-harness/docs/cloud-boot/`. This crate holds
//! what both sides must agree on:
//!
//! - [`wire`]: the request and response types of `/v1/cloud/launches`, the
//!   one launch error value [`wire::LaunchFailure`], its codes and next
//!   actions, and the message templates the server fills.
//! - [`phases`]: the server phases of a launch, over two traits:
//!   [`provider::Provider`] (boxd and the node) and
//!   [`store::LaunchStore`] (the launch record, [`record::Launch`]).
//! - [`routes`]: the axum router for `/v1/cloud/launches`, generic over the
//!   caller ([`routes::Backend`]), so aura-api and the client's tests serve
//!   the same router.
//! - `fake`: a provider with scripted faults, an in-memory store, a node
//!   and a clock, for every test layer.
//! - `fixtures`: golden JSON samples of every request, response and code.
//!   Server and client tests both read them, so either side changing the
//!   wire fails the other's tests.
//!
//! The wire changes additively within a protocol version: fields and codes
//! are added, never renamed or reused. Readers ignore unknown fields, and
//! an unknown code, phase, state or next action still parses, so a client
//! older than the API shows the server's message instead of a generic
//! denial.

pub mod env;
pub mod phases;
pub mod provider;
pub mod record;
pub mod routes;
pub mod store;
pub mod vm;
pub mod wire;

#[doc(hidden)]
pub mod fake;
#[doc(hidden)]
pub mod fixtures;
