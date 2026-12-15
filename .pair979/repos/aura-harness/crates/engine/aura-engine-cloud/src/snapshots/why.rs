//! Why a snapshot is built rather than reused, in words a user can act on.
//!
//! A snapshot's fingerprint is a hash: it says that something changed,
//! not what. So each key is kept with its parts ([`KeyParts`]: the aura
//! version, the machine size, a short hash of each lockfile, ...), stored
//! on the snapshot's record, and a rebuild compares the record's parts
//! with the wanted ones to name what changed. A snapshot whose key holds
//! but that boxd can't start machines from says what boxd said of it.
//!
//! Every rebuild shows its reason as a boot fact nothing overwrites
//! (`rebuilt because`, `base rebuilt because`), so it reaches the boot
//! journal, and logs it.

use std::collections::{BTreeMap, BTreeSet};

use super::{SnapshotBuilder, SnapshotRecord};
use crate::boot::BootReporter;
use crate::error::CloudResult;
use crate::provider::SnapshotInfo;

/// What a snapshot's fingerprint is made of, by part name.
pub(super) type KeyParts = BTreeMap<String, String>;

/// A snapshot's fingerprint and what it is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Key {
    pub(super) fingerprint: String,
    pub(super) parts: KeyParts,
}

/// The bootstrap script's version, a part of the base's key.
pub(super) const BOOTSTRAP: &str = "bootstrap";
/// The aura version and node protocol, a part of the base's key.
pub(super) const AURA: &str = "aura";
/// The machine size, a part of the base's key.
pub(super) const SIZE: &str = "size";
/// The base's fingerprint, a part of a project's key.
pub(super) const BASE: &str = "base";
/// The build command, a part of a project's key.
pub(super) const BUILD: &str = "build command";
/// The workspace format, a part of a project's key.
pub(super) const FORMAT: &str = "workspace format";
/// The sub-projects under `repos/`, a part of a project's key.
pub(super) const PROJECTS: &str = "projects";
/// What a file's part name starts with; its value is a short hash.
const FILE: &str = "file ";

/// The boot fact a project rebuild's reason goes under.
pub(super) const REBUILT_BECAUSE: &str = "rebuilt because";
/// The boot fact a base rebuild's reason goes under.
pub(super) const BASE_REBUILT_BECAUSE: &str = "base rebuilt because";

/// The reason a snapshot that was never built is built.
pub(super) const FIRST_BUILD: &str = "first build: there is no snapshot of it yet";

/// The part name of `file`'s contents.
pub(super) fn file_part(file: &str) -> String {
    format!("{FILE}{file}")
}

/// A short hash of a file's contents.
pub(super) fn short_hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex()[..12].to_string()
}

/// The sub-project folders `files` name (`repos/<name>/<file>`), joined,
/// or `none`.
pub(super) fn folders_of(files: &[String]) -> String {
    let folders: BTreeSet<&str> = files
        .iter()
        .filter_map(|file| file.rsplit_once('/').map(|(folder, _)| folder))
        .collect();
    if folders.is_empty() {
        "none".into()
    } else {
        folders.into_iter().collect::<Vec<_>>().join(", ")
    }
}

/// Why `current` doesn't hold what `wanted` keys, or `None` when its
/// fingerprint matches.
pub(super) fn key_changed(current: Option<&SnapshotRecord>, wanted: &Key) -> Option<String> {
    let Some(record) = current else {
        return Some(FIRST_BUILD.into());
    };
    if record.fingerprint == wanted.fingerprint {
        return None;
    }
    Some(match &record.parts {
        None => "the snapshot key changed (the old snapshot recorded no details)".into(),
        Some(old) => changes(old, &wanted.parts),
    })
}

/// What differs between parts `old` and `new`, one clause each.
pub(super) fn changes(old: &KeyParts, new: &KeyParts) -> String {
    let names: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    let said: Vec<String> = names
        .into_iter()
        .filter_map(|name| change(name, old.get(name), new.get(name)))
        .collect();
    if said.is_empty() {
        "the snapshot key changed".into()
    } else {
        said.join("; ")
    }
}

/// What changed of part `name`, from `old` to `new`; `None` when nothing.
fn change(name: &str, old: Option<&String>, new: Option<&String>) -> Option<String> {
    if old == new {
        return None;
    }
    if let Some(file) = name.strip_prefix(FILE) {
        return Some(match (old, new) {
            (None, _) => format!("{file} was added"),
            (_, None) => format!("{file} was removed"),
            _ => format!("{file} changed"),
        });
    }
    let was = |value: Option<&String>| value.map_or("none", String::as_str).to_string();
    Some(match name {
        BUILD => "the build command changed".into(),
        BASE => "the base image changed".into(),
        AURA => format!("aura changed ({} → {})", was(old), was(new)),
        BOOTSTRAP => format!(
            "the bootstrap script changed (v{} → v{})",
            was(old),
            was(new)
        ),
        SIZE => format!("the machine size changed ({} → {})", was(old), was(new)),
        PROJECTS => format!(
            "the projects under repos/ changed ({} → {})",
            was(old),
            was(new)
        ),
        FORMAT => format!("the workspace format changed ({} → {})", was(old), was(new)),
        other => format!("{other} changed"),
    })
}

/// Why boxd can't start machines from snapshot `name`, from what it
/// said of it (`found`); `None` when it can.
pub(super) fn not_on_boxd(name: &str, found: Option<&SnapshotInfo>) -> Option<String> {
    let Some(info) = found else {
        return Some(format!("{name} is not on boxd"));
    };
    if info.has_ready_version() {
        return None;
    }
    let mut said = format!(
        "{name} has no ready version on boxd (it is {})",
        info.status
    );
    if !info.failure_reason.is_empty() {
        said.push_str(&format!(": {}", info.failure_reason));
    }
    Some(said)
}

impl SnapshotBuilder {
    /// Why `current` can't be reused for `wanted`: its key changed, or
    /// boxd can't start machines from it. `None` only when it can be.
    pub(super) async fn stale_because(
        &self,
        current: Option<&SnapshotRecord>,
        wanted: &Key,
        boot: &BootReporter,
    ) -> CloudResult<Option<String>> {
        if let Some(why) = key_changed(current, wanted) {
            return Ok(Some(why));
        }
        match current {
            Some(record) => self.missing_on_boxd(record, boot).await,
            None => Ok(Some(FIRST_BUILD.into())),
        }
    }
}

/// Show and log that `snapshot` is rebuilt because of `reason`, under
/// boot fact `fact`.
pub(super) fn report_rebuild(boot: &BootReporter, fact: &str, snapshot: &str, reason: &str) {
    tracing::info!(
        snapshot,
        reason,
        "building a snapshot instead of reusing one"
    );
    boot.fact(fact, reason.to_string());
}
