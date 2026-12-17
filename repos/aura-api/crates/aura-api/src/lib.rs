//! aura-api: the backend Aura API.
//!
//! One hosted service that holds Aura's server-side settings (the
//! database, Resend, Blob, zauth; [`config`]), checks a caller's ZID
//! sign-in, a zauth access token ([`auth`]), serves their database
//! requests through aura-db ([`accounts`], [`devices`], [`routes`]), keeps
//! their uploads and generated media in the private Vercel Blob store
//! ([`uploads`], [`media`], [`blob`])
//! and syncs their Notes ([`notes`]: records in aura-db, contents in Blob).
//! Devices hold no database or Blob credential: this service does
//! (repos/aura-harness/docs/postgres-migration.md, section 2.5, D12).
//!
//! [`app::build`] wires it all, for a server of its own or a Vercel
//! Function.
//!
//! Not to be confused with the desktop app's hub, which is the harness's.

pub mod accounts;
pub mod app;
pub mod auth;
pub mod blob;
pub mod cloud_hubs;
pub mod config;
pub mod devices;
pub mod error;
pub mod github;
pub mod hub_auth;
pub mod hub_records;
pub mod hubs;
pub mod launches;
pub mod media;
pub mod notes;
pub mod routes;
pub mod runner;
pub mod schema;
pub mod state;
pub mod uploads;
