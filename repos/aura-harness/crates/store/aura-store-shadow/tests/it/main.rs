//! Integration tests of `aura-store-shadow`. The live ones need
//! `AURA_DB_TEST_URL` (or `DATABASE_URL`); without it they return early.

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

// The shared code's tests: one per line, sorted by name.
mod checked;
mod domains;
mod pg;
mod primary;
mod reads;
mod sync;
mod verify;

// The stores' tests, one slot each, sorted by code (`aura_db::Table`). A
// store adds its `mod` line under its own slot's comment and changes no
// other line, so stores landing in parallel merge cleanly.

// 1-3: registry

// 4-5: agent settings

// 6: memories
mod memories;

// 7-9: channels
mod channels;

// 10-12: workflows
mod workflows;

// 13-14: process history and approval rules
mod history;

// 15: owed reports
mod owed;

// 16-17: integrations
mod integrations;

// 18-19: Gate's learning data
mod gate;

// 20-21: sessions and chat notes
mod sessions;

// 22: file checkpoints
mod checkpoints;

// 25-27: cloud state
mod cloud;

// 40-41: merge queue
mod merge_queue;

// 110-112: traces
mod traces;
