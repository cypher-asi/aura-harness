//! aura-api: the backend Aura API.
//!
//! One hosted service that holds Aura's server-side settings (the
//! database, Resend, Blob, the gateway; [`config`]), checks a caller's
//! zOS sign-in through aura-gateway ([`auth`]), serves their database
//! requests through aura-db ([`accounts`], [`devices`], [`routes`]) and keeps their
//! uploads in the private Vercel Blob store ([`uploads`], [`blob`]).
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
pub mod config;
pub mod devices;
pub mod error;
pub mod routes;
pub mod state;
pub mod uploads;
