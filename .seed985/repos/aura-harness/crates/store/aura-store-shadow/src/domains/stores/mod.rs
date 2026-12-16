//! Every store the sync copies besides the record, one module each, and
//! [`ALL`] of them. Each store declares its tables and its [`Store`] in
//! its own module (`docs/postgres-stores.md`, "Adding a store").
//!
//! This file is merged by union (`.gitattributes`), so two branches that
//! each add a store merge cleanly in either order. Add your store's lines
//! and change no other line: a `// <codes>: <store>` comment and its
//! `pub mod` above `ALL` (the comment keeps rustfmt from reordering the
//! modules a union merge put side by side), and `&<store>::STORE,` in
//! `ALL`. Their order doesn't matter: the app opens the stores sorted by
//! code.

use super::Store;

// 1-3: registry
pub mod registry;
// 4-5: agent settings
pub mod settings;
// 6: memories
pub mod memories;
// 7-9: channels
pub mod channels;
// 10-12: workflows
pub mod workflows;
// 13-14: process history and approval rules
pub mod history;
// 15: owed reports
pub mod owed;
// 16-17: integrations
pub mod integrations;
// 18-19: Gate's learning data
pub mod gate;
// 20-21: sessions and chat notes
pub mod sessions;
// 22: file checkpoints
pub mod checkpoints;
// 25-27: cloud state
pub mod cloud;
// 28-29: secrets vault
pub mod vault;
// 30: spend ledgers
pub mod spend;
// 40-41: merge queue
pub mod merge_queue;
// 42: release feed
pub mod release_feed;
// 43-44: notes
pub mod notes;
// 110-112: traces
pub mod traces;

/// Every store, in no particular order.
pub const ALL: &[&Store] = &[
    &registry::STORE,
    &settings::STORE,
    &memories::STORE,
    &channels::STORE,
    &workflows::STORE,
    &history::STORE,
    &owed::STORE,
    &integrations::STORE,
    &gate::STORE,
    &sessions::STORE,
    &checkpoints::STORE,
    &cloud::STORE,
    &vault::STORE,
    &spend::STORE,
    &merge_queue::STORE,
    &release_feed::STORE,
    &notes::STORE,
    &traces::STORE,
];

#[cfg(test)]
mod tests;
