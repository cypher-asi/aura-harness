//! The stores' live tests, one module each, against a real local store
//! and a throwaway Postgres.
//!
//! This file is merged by union (`.gitattributes`), so two branches that
//! each add a store's tests merge cleanly in either order. Add your
//! store's two lines and change no other line: a `// <store>` comment
//! (it keeps rustfmt from reordering the modules a union merge put side
//! by side) and its `mod`.

// registry
mod registry;
// agent settings
mod settings;
// memories
mod memories;
// channels
mod channels;
// workflows
mod workflows;
// process history and approval rules
mod history;
// owed reports
mod owed;
// integrations
mod integrations;
// Gate's learning data
mod gate;
// sessions and chat notes
mod sessions;
// file checkpoints
mod checkpoints;
// cloud state
mod cloud;
// secrets vault
mod vault;
// spend ledgers
mod spend;
// merge queue
mod merge_queue;
// release feed
mod release_feed;
// notes
mod notes;
// traces
mod traces;
