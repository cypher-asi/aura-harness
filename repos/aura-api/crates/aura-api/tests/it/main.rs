//! aura-api's integration tests: the HTTP routes against a stub
//! aura-gateway on `127.0.0.1:0` and an in-memory database. They need no
//! Postgres; aura-db's own live tests cover the queries. `schema` alone
//! runs against a live Postgres, when `AURA_DB_TEST_URL` names one.

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod account;
mod cloud_hub;
mod devices;
mod fake_blob;
mod github;
mod health;
mod hub;
mod hub_client;
mod hub_records;
mod hub_tokens;
mod launch_store;
mod media;
mod notes;
mod published;
mod schema;
mod support;
mod uploads;
