//! A trusted, owner-only data directory, never the agent's workspace.
//! Keyed by recipient and digest of the complete canonical manifest, so
//! the same selection resumes after restart but a changed file, sender or
//! recipient cannot pick up another transfer. No workspace path appears in
//! a storage key. Only the atomic manifest rename makes an offer visible.

use super::{AgentId, Error, Manifest, Transfer};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tokio::fs::{self, File};
use tokio::io::AsyncWriteExt;

const MISSING: Error = Error::Rejected("no complete private bundle for this member and ID");
const MANIFEST: &str = "manifest.json";

pub(super) fn is_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn folder(root: &Path, recipient: &str, id: &str) -> PathBuf {
    root.join("private-assets-v1").join(recipient).join(id)
}

pub(super) struct Bundle {
    dir: PathBuf,
    pub manifest: Manifest,
}

/// Unlock explicitly: concurrent Git children can briefly inherit a lock
/// descriptor before exec, even with close-on-exec set.
pub(super) struct BundleLock(std::fs::File);

impl Drop for BundleLock {
    fn drop(&mut self) {
        // Closing the descriptor still releases the lock if unlock fails.
        let _ = self.0.unlock();
    }
}

impl Bundle {
    pub async fn prepare(root: &Path, manifest: Manifest) -> Transfer<Self> {
        let id = digest(&serialize(&manifest)?);
        let dir = folder(root, &manifest.recipient, &id);
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        builder.mode(0o700);
        builder.create(&dir).await?;
        Ok(Self { dir, manifest })
    }

    pub async fn load(root: &Path, caller: AgentId, id: &str) -> Transfer<Self> {
        if !is_digest(id) {
            return Err(MISSING);
        }
        let recipient = caller.to_hex();
        let dir = folder(root, &recipient, id);
        let path = dir.join(MANIFEST);
        if fs::metadata(&path).await.map_err(|_| MISSING)?.len() > 128 * 1024 {
            return Err(MISSING);
        }
        let bytes = fs::read(path).await.map_err(|_| MISSING)?;
        if digest(&bytes) != id {
            return Err(MISSING);
        }
        let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|_| MISSING)?;
        if manifest.recipient != recipient {
            return Err(MISSING);
        }
        Ok(Self { dir, manifest })
    }

    pub fn object(&self, index: usize) -> PathBuf {
        self.dir.join(index.to_string())
    }

    /// Process-scoped locks release on crash. Fail fast rather than queueing
    /// another transfer behind a large upload or racing a retry.
    pub async fn lock(&self) -> Transfer<BundleLock> {
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join("lock"))
            .await?
            .into_std()
            .await;
        lock.try_lock()
            .map_err(|_| Error::Rejected("private bundle busy or cannot lock; retry later"))?;
        Ok(BundleLock(lock))
    }

    pub async fn publish(self) -> Transfer<String> {
        let bytes = serialize(&self.manifest)?;
        let tmp = self.dir.join("pending");
        let mut file = File::create(&tmp).await?;
        file.write_all(&bytes).await?;
        file.flush().await?;
        file.sync_all().await?;
        drop(file);
        fs::rename(tmp, self.dir.join(MANIFEST)).await?;
        Ok(digest(&bytes))
    }
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn serialize(manifest: &Manifest) -> Transfer<Vec<u8>> {
    serde_json::to_vec(manifest).map_err(|_| Error::Rejected("cannot encode asset manifest"))
}
