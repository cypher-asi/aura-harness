//! The crate's one integration test binary (`.cursor/rules.md` 1.6).

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod mention_fixtures;
mod round_trips;
