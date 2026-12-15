//! The index of the snapshots built, kept in
//! `AURA_HOME/cloud/snapshots.json`.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::SnapshotBuilder;
use crate::error::{CloudError, CloudResult};

/// One snapshot as the index remembers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotRecord {
    /// Snapshot name.
    pub name: String,
    /// Fingerprint it was built for.
    pub fingerprint: String,
    /// Project commit it holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// boxd version.
    pub version: u64,
    /// When it was built, Unix milliseconds.
    pub built_ms: u64,
    /// The aura build its machines start with ([`crate::fleet::build_digest`]),
    /// when the hub uploaded one: a machine made from it gets the hub's
    /// build before its first claim when they differ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aura_build: Option<String>,
    /// Builds in a row made on the snapshot before (keeping its build
    /// output) since the last one made on the base.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub warm: u32,
    /// The crates the last build on the base compiled: about what the
    /// next one does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crates: Option<u64>,
    /// What [`Self::fingerprint`] was made of (the aura version, each
    /// lockfile's hash, ...), so a rebuild can say what changed. `None`
    /// on records saved before they were kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<std::collections::BTreeMap<String, String>>,
    /// Whether it holds the project fetched but not built (a light
    /// snapshot, `light.rs`): its full build follows in the background.
    #[serde(default, skip_serializing_if = "is_false")]
    pub light: bool,
}

const fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde's skip_serializing_if passes a reference
const fn is_false(b: &bool) -> bool {
    !*b
}

/// The snapshots built, by key
/// ([`BASE_SNAPSHOT`](crate::names::BASE_SNAPSHOT) or a project id),
/// kept in `AURA_HOME/cloud/snapshots.json`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotIndex {
    /// Records by key.
    pub records: BTreeMap<String, SnapshotRecord>,
}

impl SnapshotIndex {
    /// Read the index; a missing or unreadable file is an empty index.
    pub async fn load(path: &Path) -> Self {
        match tokio::fs::read(path).await {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|err| {
                tracing::warn!(path = %path.display(), error = %err, "snapshot index unreadable; starting empty");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    /// Write the index atomically (temp file, then rename).
    ///
    /// # Errors
    ///
    /// When the file can't be written.
    pub async fn save(&self, path: &Path) -> CloudResult<()> {
        if let Some(dir) = path.parent() {
            tokio::fs::create_dir_all(dir)
                .await
                .map_err(|err| CloudError::io(format!("create {}", dir.display()), err))?;
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(|err| CloudError::InvalidResponse {
            op: "snapshot index",
            message: err.to_string(),
        })?;
        let tmp = path.with_extension("json.tmp");
        tokio::fs::write(&tmp, bytes)
            .await
            .map_err(|err| CloudError::io(format!("write {}", tmp.display()), err))?;
        tokio::fs::rename(&tmp, path)
            .await
            .map_err(|err| CloudError::io(format!("replace {}", path.display()), err))
    }
}

impl SnapshotBuilder {
    pub(super) async fn record(&self, key: &str) -> Option<SnapshotRecord> {
        let mut guard = self.index.lock().await;
        self.loaded(&mut guard).await.records.get(key).cloned()
    }

    /// Remember `record` under `key`, keeping every other record the
    /// index file holds.
    pub(super) async fn store(&self, key: &str, record: SnapshotRecord) -> CloudResult<()> {
        let mut guard = self.index.lock().await;
        let index = self.loaded(&mut guard).await;
        index.records.insert(key.to_string(), record);
        index.save(&self.index_path).await
    }

    /// Forget the record under `key`, keeping every other one.
    pub(super) async fn forget(&self, key: &str) -> CloudResult<()> {
        let mut guard = self.index.lock().await;
        let index = self.loaded(&mut guard).await;
        index.records.remove(key);
        index.save(&self.index_path).await
    }

    /// The index in `guard`, read from its file first when it hasn't
    /// been: a change written to an index never read would drop every
    /// record the file holds.
    async fn loaded<'a>(&self, guard: &'a mut Option<SnapshotIndex>) -> &'a mut SnapshotIndex {
        if guard.is_none() {
            *guard = Some(SnapshotIndex::load(&self.index_path).await);
        }
        guard.get_or_insert_with(SnapshotIndex::default)
    }
}
