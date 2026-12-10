//! Integration tests of `z-billing-service`: one binary, a module per
//! area. They run the real router on a `MemoryStore` and sign users in
//! with real HS256 tokens (`common`).
//!
//! `stripe` needs Stripe test keys and `live_api` a running service: both
//! are `#[ignore]`d. `lago` needs a Lago instance and skips without one.
//!
//! ```sh
//! cargo test -p z-billing-service --test it
//! cargo test -p z-billing-service --test it stripe:: -- --ignored --nocapture
//! ```

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod accounts;
mod auth;
mod common;
mod concurrency;
mod cors;
mod credits;
mod health;
mod lago;
mod live_api;
mod referral;
mod settings_races;
mod stripe;
mod subscriptions;
mod usage;
mod webhooks;
