//! aura-mobile's integration tests: the app against a stub zauth and a
//! stub aura-api on `127.0.0.1:0`.

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod api;
mod phone;
mod renewal;
mod sign_in;
mod zauth;
