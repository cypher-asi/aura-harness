//! # aura-engine-cloud
//!
//! Layer: engine
//!
//! Cloud agents on boxd machines (<https://boxd.sh>): each cloud agent's
//! kernel runs in an aura node on a boxd microVM of its own, and the
//! local app is the hub that creates, sleeps, wakes and destroys those
//! machines, mirrors their records and routes their mail.
//!
//! ## Surface
//!
//! - [`token`]: `BOXD_API_KEY` to a one-hour JWT, shared app-wide.
//! - [`provider`]: the [`VmProvider`] seam and its domain types;
//!   [`boxd`] implements it over boxd's gRPC API, [`fake`] in memory.
//! - [`fleet`]: the machine of every cloud agent and its lifecycle
//!   (create, claim, idle hibernation, wake, destroy, orphan sweep),
//!   recorded on ledger agents through a [`fleet::VmLedger`].
//! - [`snapshots`]: base and per-project snapshots holding a finished
//!   build and a running node, keyed by a fingerprint.
//! - [`glibc`]: the glibc a Linux aura binary needs versus the one the
//!   machines have, checked before a base snapshot is built.
//! - [`delta`]: the project files a machine gets on top of its snapshot,
//!   never including `.env` files.
//! - [`host`]: samples a host's name, addresses, CPU, memory and disk.
//! - [`hub`]: the [`hub::CloudHub`] that moves agents to and from their
//!   machines (place and recall), mirrors their records into the local
//!   store, drives their turns and routes their mail over the mesh; with
//!   the machine ledger writer, vault plan credentials, the node client
//!   and `aura cloud setup`.
//! - [`machine_env`]: the allowlisted environment a machine gets.
//! - [`proxy_port`]: the port a machine's domain reaches, pinned to its
//!   node's.
//! - [`cost`]: metered usage plus a live estimate since the last reading.
//! - [`replica`]: checks and mirrors a node's record pages into the
//!   local store.
//! - [`mesh`]: the directory of which node holds which agent, mail ids
//!   and dedup.
//! - [`plans`]: each user's plan tokens as boxd host-bound secrets.
//! - [`github`]: the GitHub App client that mints one-repository
//!   installation tokens; [`repos`] keeps them in boxd host-bound
//!   secrets, one per repository.
//! - [`workspace`]: the shell that keeps a machine's workspace a real
//!   clone on its agent's branch, and the base it diffs against.
//! - [`names`]: machine and ledger names.
//! - [`build_cache`]: the cloud builds the merge queue runner publishes
//!   after each landing, which the hub adopts and machines download
//!   instead of an upload from the user's computer.
//! - [`boot`]: what a machine coming up shows while it happens, for the
//!   chat's boot console.
//!
//! ## Invariants
//!
//! - The boxd key and tokens never leave this process: machines get an
//!   explicit env allowlist, and node tokens travel only over boxd's
//!   authenticated `Exec`.
//! - The GitHub App key, App JWTs and repository tokens never leave this
//!   process either: machines hold only `bxds_` placeholders.
//! - A machine's domain stays on its node: the fleet pins it to
//!   [`machine_env::NODE_PORT`], so a server an agent starts there can't
//!   take it ([`proxy_port`]).
//! - Every external call has a timeout (rules.md §6.2).

pub mod api_keys;
pub mod boot;
pub mod boxd;
pub mod build_cache;
pub mod build_provider;
pub mod cost;
pub mod delta;
pub mod disk;
pub mod error;
pub mod exec_errors;
pub mod fake;
pub mod fleet;
pub mod github;
pub mod glibc;
pub mod host;
mod host_secret;
pub mod hub;
pub mod hub_host;
pub mod machine_env;
pub mod machine_up;
mod managed;
pub mod mesh;
pub mod names;
pub mod plans;
pub mod provider;
pub mod proxy_port;
pub mod queue_runner;
pub mod replica;
pub mod repos;
pub mod roster;
pub mod sd_notify;
pub mod sizes;
pub mod smoke;
pub mod snapshots;
#[cfg(test)]
mod test_git;
pub mod token;
pub mod vault_sync;
pub mod vm_names;
pub mod work_recovery;
pub mod workspace;
pub mod workspace_setup;
pub mod zid_gate;

pub mod proto {
    //! Code generated from boxd's vendored `api.proto` (`boxd.api.v1`).
    #![allow(
        clippy::all,
        clippy::pedantic,
        clippy::nursery,
        missing_docs,
        rustdoc::all,
        unreachable_pub
    )]
    tonic::include_proto!("boxd.api.v1");
}

pub use boot::{BootEvent, BootReporter, BootStage, StageState};
pub use boxd::BoxdProvider;
pub use error::{CloudError, CloudResult};
pub use fake::FakeProvider;
pub use github::{
    ApiRepoTokens, BrokerAccess, BrokerApp, BrokerAsk, BrokerError, BrokerToken, GithubApp,
    TokenBroker,
};
pub use managed::grant::AgentGrant;
pub use provider::{
    Balance, ExecOutput, HostSecret, MachineInfo, MachineLimit, MachineOrigin, MachineStatus,
    NamedProxy, NewMachine, OrgUsage, SnapshotInfo, UsageReading, VmProvider,
};
pub use proxy_port::ProxyPort;
pub use token::TokenSource;
