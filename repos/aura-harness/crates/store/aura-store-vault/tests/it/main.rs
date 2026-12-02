//! aura-store-vault's integration tests: the vault over a real RocksDB
//! store. They share one binary; add a test file here as a module.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod sealing;
mod store;
mod support;
