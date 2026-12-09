//! Integration tests of `aura-store-notes`, on real folders in
//! `tempfile` directories.

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod cloud;
mod files;
mod index;
mod revisions;
mod roots;
mod support;
mod trash;
mod tree;
mod watch;
