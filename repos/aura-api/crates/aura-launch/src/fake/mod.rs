//! Fakes for every test layer (`docs/cloud-boot/testing.md`, section 1):
//! a provider with scripted faults, an in-memory store with Postgres's
//! rules, a node that answers like aura-node, and a hand-driven clock.
//! Compiled in and hidden, never behind a cargo feature.

mod backend;
pub mod contract;
mod env;
mod node;
mod provider;
mod store;

pub use backend::{release, FakeBackend, BASE, BUILD, TOKEN};
pub use env::{CountingEntropy, FakeClock};
pub use node::{NodeHandler, ScriptedNode};
pub use provider::{Call, FakeFault, FakeProvider};
pub use store::{Contents, MemoryStore, Row};
