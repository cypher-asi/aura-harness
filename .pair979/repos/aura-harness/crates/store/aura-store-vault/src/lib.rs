//! # aura-store-vault
//!
//! Layer: store
//!
//! The hub's secrets vault: the passwords, API keys and tokens that
//! integrations sign in with, and secrets the user adds. Design:
//! `docs/render-network-and-vault.md`, section 4 (phase V1).
//!
//! ## Storage
//!
//! Two column families of the hub's RocksDB:
//!
//! | Family | Key | Value |
//! |---|---|---|
//! | `vault` | `meta/<name>` | [`EntryMeta`] as JSON |
//! | | `val/<name>` | the value, sealed under the vault key |
//! | | `vk/<version:020>` | the vault key's 32 bytes |
//! | `vault_audit` | big-endian `u64` seq | [`AuditEvent`] as JSON |
//!
//! ## Invariants
//!
//! - **No row is written in plain text.** Every value in both families
//!   is sealed by the store's cipher; a store opened without a key gets a
//!   vault kept in memory for the session, with a warning.
//! - **A value is sealed twice:** `val/` rows are sealed under the vault
//!   key (VK) before the store seals them. The sealed plaintext holds the
//!   entry's name, version and kind, checked against the meta row on
//!   opening, so a row copied over another entry's or an older version
//!   put back is [`VaultError::Tampered`] and never used.
//! - **No value leaves except through [`Vault::use_secret`]**, which
//!   checks the entry's [`Policy`] (integrations, then agents and
//!   channels), **and [`Vault::reveal`]**, which needs the typed name.
//!   [`SecretValue`] zeroizes on drop, prints `…` and has no `Serialize`.
//! - **No audit event, meta row or error holds a value**, nor anything
//!   derived from one beyond the 8-character fingerprint.
//! - **Changes are atomic:** create, rotate and delete write the meta
//!   row, the value row and the audit row in one batch, under one lock;
//!   `rekey` re-seals every value and drops the old key in one batch.
//! - **Limits:** [`MAX_ENTRIES`] entries, values of [`MAX_VALUE_BYTES`],
//!   names of `[a-z0-9._-]{1,128}`, audit rows kept
//!   [`AUDIT_RETENTION_MS`].
//!
//! ## Failure modes
//!
//! - A lost store key loses every value: the VK is sealed by it. Nothing
//!   recovers it, by design; the user re-enters keys at each service.
//! - A failed write changes nothing, audit included.
//!
//! ## Threading
//!
//! Every call is blocking IO: run it in `spawn_blocking`. Open one
//! [`Vault`] per store and share it.

#![forbid(unsafe_code)]

mod audit;
mod clock;
mod entry;
mod error;
mod keyring;
mod name;
mod policy;
mod rows;
mod seal;
mod value;
mod vault;

pub use audit::{AuditAction, AuditEvent, AuditFilter, AUDIT_RETENTION_MS};
pub use clock::{Clock, FixedClock, SystemClock};
pub use entry::{
    CloudDelivery, EntryMeta, EntryStatus, NewMeta, EXPIRING_WITHIN_MS, MAX_LABEL_CHARS,
};
pub use error::VaultError;
pub use name::EntryName;
pub use policy::{Access, DenyReason, Policy, Principal, RevealGrant, UseContext};
pub use value::{SecretKind, SecretValue, MAX_VALUE_BYTES};
pub use vault::{RekeyStats, Vault, MAX_ENTRIES};
