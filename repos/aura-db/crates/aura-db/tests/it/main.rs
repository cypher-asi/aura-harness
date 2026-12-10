//! Integration tests of `aura-db`: one binary, a module per area. The
//! live ones need `AURA_DB_TEST_URL` (or `DATABASE_URL`); without it they
//! return early.

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod blobs;
mod live;
mod record;
mod rows;
mod schema;
mod support;
mod tenancy;
