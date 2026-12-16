//! One atomic record per original repository; no token material on disk.
//!
//! ## Invariants
//!
//! - A record is keyed by the repository name a project's machines were
//!   placed with (its *original*), which never changes: the runner's
//!   machine, the boxd secret and every placement keep that key.
//! - `id` is GitHub's immutable repository id, written once from a token
//!   grant (or GitHub confirming a rename) and never replaced: a later grant for
//!   another id is refused, whatever its name.
//! - `aliases` lists every name verified for `id` before `canonical`, so a
//!   delivery interrupted between two renames can still be retried.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::{CloudError, CloudResult};
use crate::github::RepoRef;

/// The verified destination behind an unchanged placement and secret name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoBinding {
    /// Immutable GitHub repository ID (not the installation ID).
    pub id: u64,
    /// Verified name used for GitHub requests.
    pub canonical: RepoRef,
    /// Names verified for `id` before `canonical`, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<RepoRef>,
}

impl RepoBinding {
    /// Every name a clone of this repository may still have as its origin:
    /// the original, each earlier verified name, and the current one.
    #[must_use]
    pub fn known_names(&self, original: &RepoRef) -> Vec<RepoRef> {
        let mut names = vec![original.clone()];
        for name in self.aliases.iter().chain([&self.canonical]) {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        names
    }

    /// This binding moved to `canonical`, keeping the name it had.
    #[must_use]
    pub fn renamed(&self, canonical: RepoRef) -> Self {
        let mut aliases = self.aliases.clone();
        if self.canonical != canonical && !aliases.contains(&self.canonical) {
            aliases.push(self.canonical.clone());
        }
        aliases.retain(|alias| alias != &canonical);
        Self {
            id: self.id,
            canonical,
            aliases,
        }
    }
}

pub(super) fn refused(message: &impl ToString) -> CloudError {
    CloudError::InvalidResponse {
        op: "repository binding",
        message: message.to_string(),
    }
}

pub(super) fn validate(repo: &RepoRef) -> CloudResult<()> {
    if RepoRef::from_full_name(&repo.full_name()).as_ref() != Some(repo) {
        return Err(refused(&"invalid repository name"));
    }
    Ok(())
}

/// Where bindings live: a folder, or memory for a hub without a home.
/// A clone shares both: a [`super::RepoSync::reader`] uses its writer's pins.
#[derive(Default, Clone)]
pub(super) struct Bindings {
    pub(super) dir: Option<PathBuf>,
    memory: Arc<Mutex<HashMap<RepoRef, RepoBinding>>>,
}

fn filename(repo: &RepoRef) -> String {
    format!(
        "{}.json",
        blake3::hash(repo.full_name().as_bytes()).to_hex()
    )
}

impl Bindings {
    /// `repo`'s binding, read on a blocking thread.
    pub(super) async fn get(&self, repo: &RepoRef) -> CloudResult<Option<RepoBinding>> {
        validate(repo)?;
        let Some(dir) = self.dir.clone() else {
            return Ok(self.memory.lock().get(repo).cloned());
        };
        let path = dir.join(filename(repo));
        tokio::task::spawn_blocking(move || read(&path))
            .await
            .map_err(|e| refused(&e))?
    }

    /// Write `binding` for `repo` atomically. `first` refuses to replace
    /// one already there, so two first syncs can't pin two ids.
    pub(super) async fn save(
        &self,
        repo: &RepoRef,
        binding: &RepoBinding,
        first: bool,
    ) -> CloudResult<()> {
        if binding.id == 0 {
            return Err(refused(&"missing repository ID"));
        }
        validate(&binding.canonical)?;
        let Some(dir) = self.dir.clone() else {
            let mut memory = self.memory.lock();
            if first && memory.contains_key(repo) {
                return Err(refused(&"repository already pinned"));
            }
            memory.insert(repo.clone(), binding.clone());
            return Ok(());
        };
        let (name, binding) = (filename(repo), binding.clone());
        tokio::task::spawn_blocking(move || write(&dir, &name, &binding, first))
            .await
            .map_err(|e| refused(&e))?
    }
}

fn read(path: &std::path::Path) -> CloudResult<Option<RepoBinding>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(CloudError::io("read repository binding", e)),
    };
    let binding: RepoBinding = serde_json::from_slice(&bytes).map_err(|e| refused(&e))?;
    validate(&binding.canonical)?;
    if binding.id == 0 {
        return Err(refused(&"invalid pinned ID"));
    }
    Ok(Some(binding))
}

fn write(dir: &std::path::Path, name: &str, binding: &RepoBinding, first: bool) -> CloudResult<()> {
    let io = |e| CloudError::io("persist repository binding", e);
    fs::create_dir_all(dir).map_err(io)?;
    let tmp = tempfile::NamedTempFile::new_in(dir).map_err(io)?;
    serde_json::to_writer(tmp.as_file(), binding).map_err(|e| refused(&e))?;
    tmp.as_file().sync_all().map_err(io)?;
    let dest = dir.join(name);
    if first {
        tmp.persist_noclobber(dest)
    } else {
        tmp.persist(dest)
    }
    .map_err(|e| io(e.error))?;
    #[cfg(unix)]
    fs::File::open(dir).and_then(|f| f.sync_all()).map_err(io)?;
    Ok(())
}
