//! Integration tests of `aura-store-shadow`. The live ones need
//! `AURA_DB_TEST_URL` (or `DATABASE_URL`); without it they return early.

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod channels;
mod checked;
mod checkpoints;
mod cloud;
mod domains;
mod gate;
mod history;
mod integrations;
mod merge_queue;
mod owed;
mod pg;
mod primary;
mod reads;
mod sessions;
mod sync;
mod traces;
mod verify;
mod workflows;
