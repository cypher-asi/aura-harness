//! Integration tests of `aura-store-shadow`. The live ones need
//! `AURA_DB_TEST_URL` (or `DATABASE_URL`); without it they return early.

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

// The shared code's tests. Each store's are in `stores/`, so adding a
// store changes no line here.
mod checked;
mod pg;
mod primary;
mod reads;
mod stores;
mod sync;
mod union_merge;
mod verify;
