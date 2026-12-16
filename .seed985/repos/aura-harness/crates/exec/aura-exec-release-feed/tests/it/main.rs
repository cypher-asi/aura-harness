//! The release feed's integration tests: git repos in temporary folders,
//! a stubbed model and a temporary store.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod backfill;
mod failures;
mod hook;
mod idempotency;
mod support;
