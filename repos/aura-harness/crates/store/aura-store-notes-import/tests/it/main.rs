//! Integration tests of `aura-store-notes-import`, on fixture copies of
//! textcat's settings file and both databases, built in temp folders in
//! the shapes textcat writes.

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod fixture;
mod import;
