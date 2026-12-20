//! # aura-exec-traits
//!
//! Layer: exec
//!
//! The exec layer's seams: the executor and spawn-hook traits, the hooks
//! tools call out through (agent control, subagent dispatch, file changes,
//! background processes, automaton control), the [`domain::DomainApi`]
//! the domain tools call, the CPU priority the commands agents run
//! start at ([`priority`]), how many builds run at once
//! ([`build_slots`]), and the supervisor's variables none of them
//! inherit ([`supervisor_env`]).
//!
//! The crate depends only on `aura-core-types` (plus non-aura deps), so the
//! tool catalog, the kernel, and every hook implementor can depend on it
//! without depending on each other.

#![forbid(unsafe_code)]

pub mod build_slots;
mod delivery;
pub mod domain;
mod executor;
mod hooks;
pub mod priority;
mod router;
mod scratch;
mod spawn_hook;
pub mod supervisor_env;

pub use delivery::DeliveryMode;
pub use domain::{DomainError, DomainResult};
pub use executor::{
    decode_tool_effect, DecodedToolResult, ExecuteContext, ExecuteLimits, Executor, ExecutorError,
};
pub use hooks::{
    AgentControlHook, AgentMessage, AgentReadHook, AutomatonController, AutomatonRun,
    BackgroundJob, BackgroundProcess, BackgroundProcessHook, CommandOutputHook, FileChangeHook,
    SubagentDispatchHook,
};
pub use router::ExecutorRouter;
pub use scratch::RunScratch;
pub use spawn_hook::{ChildAgentSpec, NoopSpawnHook, SpawnError, SpawnHook, SpawnOutcome};
