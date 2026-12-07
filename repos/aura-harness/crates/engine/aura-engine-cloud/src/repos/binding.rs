//! One atomic record per original repository; no token material on disk.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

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
}

pub(super) fn refused(message: impl ToString) -> CloudError {
    CloudError::InvalidResponse {
        op: "repository binding",
        message: message.to_string(),
    }
}

pub(super) fn validate(repo: &RepoRef) -> CloudResult<()> {
    if RepoRef::from_full_name(&repo.full_name()).as_ref() != Some(repo) {
        return Err(refused("invalid repository name"));
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Bindings {
    pub(super) dir: Option<PathBuf>,
    memory: Mutex<HashMap<RepoRef, RepoBinding>>,
}

fn filename(repo: &RepoRef) -> String {
    format!(
        "{}.json",
        blake3::hash(repo.full_name().as_bytes()).to_hex()
    )
}

impl Bindings {
    pub(super) fn get(&self, repo: &RepoRef) -> CloudResult<Option<RepoBinding>> {
        validate(repo)?;
        let Some(dir) = &self.dir else {
            return Ok(self.memory.lock().get(repo).cloned());
        };
        let bytes = match fs::read(dir.join(filename(repo))) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(CloudError::io("read repository binding", e)),
        };
        let binding: RepoBinding = serde_json::from_slice(&bytes).map_err(refused)?;
        validate(&binding.canonical)?;
        if binding.id == 0 {
            return Err(refused("invalid pinned ID"));
        }
        Ok(Some(binding))
    }

    pub(super) fn save(
        &self,
        repo: &RepoRef,
        binding: &RepoBinding,
        first: bool,
    ) -> CloudResult<()> {
        if binding.id == 0 {
            return Err(refused("missing repository ID"));
        }
        let Some(dir) = &self.dir else {
            self.memory.lock().insert(repo.clone(), binding.clone());
            return Ok(());
        };
        let io = |e| CloudError::io("persist repository binding", e);
        fs::create_dir_all(dir).map_err(io)?;
        let tmp = tempfile::NamedTempFile::new_in(dir).map_err(io)?;
        serde_json::to_writer(tmp.as_file(), binding).map_err(refused)?;
        tmp.as_file().sync_all().map_err(io)?;
        let dest = dir.join(filename(repo));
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
}
