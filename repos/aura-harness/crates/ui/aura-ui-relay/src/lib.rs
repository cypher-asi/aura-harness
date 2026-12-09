//! `aura-ui-relay`: what a desktop shares with the phone app, and the
//! client of aura-api's device relay that carries it
//! (`repos/aura-api/README.md`, "The device relay";
//! `docs/native-app.md`).
//!
//! Layer: ui
//!
//! A desktop publishes a [`DeviceState`]: its channels, each with the
//! recent timeline of its coordinator's chat and channel posts, the reply
//! being written and the tool calls waiting for approval. A phone lists
//! the published states ([`Client::devices`]) and leaves [`Command`]s for
//! a desktop ([`Client::send`]), which takes each one, applies it and
//! deletes it ([`Client::commands`], [`Client::take`]).
//!
//! # Invariants
//!
//! - The wire is versioned by [`PROTOCOL`]; every field added later has a
//!   serde default, so an older reader still reads a newer state.
//! - A command a reader doesn't know is skipped, never fatal: a newer
//!   phone can't stop an older desktop from taking the rest.
//! - Tokens go only to the one origin the client was made for: HTTPS, or
//!   HTTP on loopback for development ([`Client::new`]).

mod client;
mod wire;

pub use client::{Client, Device, RelayError, Waiting};
pub use wire::{
    clip_end, clip_start, Approval, Author, Channel, Command, DeviceState, Message, MAX_MESSAGES,
    MAX_TEXT_BYTES, PROTOCOL,
};

#[cfg(test)]
mod tests;

// `workspace-hack` is here only to unify dependency features
// (cargo-hakari); no code names it. This crate has no other workspace
// dependency that would resolve it, so without this import cargo's
// `unused_dependencies` lint warns about it.
use workspace_hack as _;
