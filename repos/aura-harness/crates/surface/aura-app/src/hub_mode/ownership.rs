//! Offline single-owner transfer for a provisioned pair of hubs.
//!
//! Even generations belong to desktop, odd to cloud. Only the current
//! owner can issue the next receipt, and only AFTER durably fencing itself.
//! No lease timeout or reconnect ever confers authority. Keep these local
//! journals OUT of replicated data and backups restored during migration.
//! Requires two trusted, non-cloned stores, local locks and durable rename.
//! See `docs/hub-ownership.md` for the operator and recovery contract.

use super::HubMode;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const DIRECTORY: &str = ".hub-ownership-v1";

/// A refused operation never authorizes dispatch. Re-read state after IO errors.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Storage unavailable or incomplete.
    #[error("hub ownership storage: {0}")]
    Storage(#[from] std::io::Error),
    /// Another transition or dispatcher holds the local lock.
    #[error("cannot exclusively lock hub ownership: {0}")]
    Locked(#[from] std::fs::TryLockError),
    /// Not a readable journal.
    #[error("invalid hub ownership journal: {0}")]
    Journal(#[from] serde_json::Error),
    /// The operation cannot safely proceed.
    #[error("hub ownership refused: {0}")]
    Refused(&'static str),
}

/// The exact state a transfer or recovery decision was made against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    /// Monotonic fencing number.
    pub generation: u64,
    /// New on every admission and reconciliation, even within a generation.
    pub revision: Uuid,
    /// A run might have dispatched work. Reconcile before resuming.
    pub uncertain: bool,
}

/// Transfer proof delivered alongside the final synchronized checkpoint.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    generation: u64,
    checkpoint: [u8; 32],
    proof: [u8; 32],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    cloud: bool,
    key: [u8; 32],
    status: Status,
    checkpoint: [u8; 32],
    departed: Option<Status>,
}

impl Journal {
    fn owns(&self) -> bool {
        self.cloud == (self.status.generation % 2 == 1)
    }

    fn receipt(&self) -> Receipt {
        let generation = self.status.generation;
        let mut mac = blake3::Hasher::new_keyed(&self.key);
        mac.update(b"aura/hub-handoff/v1");
        mac.update(&generation.to_le_bytes());
        mac.update(&self.checkpoint);
        Receipt {
            generation,
            checkpoint: self.checkpoint,
            proof: mac.finalize().into(),
        }
    }
}

/// Provision once, offline, with both stopped data directories accessible.
/// Never overwrite a journal. Partial setup requires inspection, not re-pairing.
///
/// # Errors
/// Refuses existing pairs and filesystems without durable directory sync.
pub fn pair(desktop: &Path, cloud: &Path) -> Result<(), Error> {
    let mut key = [0; 32];
    key[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    key[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    for (root, is_cloud) in [(cloud, true), (desktop, false)] {
        let dir = root.join(DIRECTORY);
        fs::create_dir(&dir)?;
        File::open(root)?.sync_all()?;
        let lock = Lock::acquire(File::create_new(dir.join("lock"))?)?;
        let journal = Journal {
            key,
            cloud: is_cloud,
            checkpoint: [0; 32],
            departed: None,
            status: Status {
                generation: 0,
                revision: Uuid::new_v4(),
                uncertain: false,
            },
        };
        Peer {
            dir,
            journal,
            _lock: lock,
        }
        .save()?;
    }
    Ok(())
}

/// Exclusive local lock, released when the guard drops.
///
/// `flock` belongs to the open file description, and a child forked by any
/// thread shares it until it execs, so closing our descriptor alone can leave
/// the hub locked for that window. An explicit unlock releases it regardless.
struct Lock(File);

impl Lock {
    fn acquire(file: File) -> Result<Self, Error> {
        file.try_lock()?;
        Ok(Self(file))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Drop cannot report failure; the close that follows still releases
        // the lock once any inherited copies are closed.
        let _ = self.0.unlock();
    }
}

/// Exclusive local transition. Drop before starting a session or making RPCs.
pub struct Peer {
    dir: PathBuf,
    journal: Journal,
    _lock: Lock,
}

impl Peer {
    /// Lock a paired hub. Never creates or resets missing state.
    ///
    /// # Errors
    /// Refuses a busy, unreadable or wrong-side journal.
    pub fn open(root: &Path, mode: HubMode) -> Result<Self, Error> {
        let dir = root.join(DIRECTORY);
        let lock = Lock::acquire(
            File::options()
                .read(true)
                .write(true)
                .open(dir.join("lock"))?,
        )?;
        let file = File::open(dir.join("state"))?;
        if file.metadata()?.len() > 4096 {
            return Err(Error::Refused("oversized journal"));
        }
        let mut bytes = Vec::new();
        file.take(4096).read_to_end(&mut bytes)?;
        let Some((checksum, body)) = bytes.split_at_checked(32) else {
            return Err(Error::Refused("incomplete journal"));
        };
        if blake3::hash(body).as_bytes() != checksum {
            return Err(Error::Refused("damaged journal"));
        }
        let journal: Journal = serde_json::from_slice(body)?;
        if journal.cloud != mode.is_cloud() {
            return Err(Error::Refused("wrong hub mode"));
        }
        Ok(Self {
            dir,
            journal,
            _lock: lock,
        })
    }

    fn save(&self) -> Result<(), Error> {
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
        let body = serde_json::to_vec(&self.journal)?;
        tmp.write_all(blake3::hash(&body).as_bytes())?;
        tmp.write_all(&body)?;
        tmp.as_file().sync_all()?;
        tmp.persist(self.dir.join("state")).map_err(|e| e.error)?;
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }

    /// Current compare-and-swap token.
    #[must_use]
    pub fn status(&self) -> Status {
        self.journal.status
    }

    /// Fence this stopped owner before handing the checkpoint to the peer.
    /// Retrying the identical request returns the same receipt.
    ///
    /// # Errors
    /// Refuses stale, uncertain or non-owner transfers and failed persistence.
    pub fn depart(mut self, expected: Status, checkpoint: [u8; 32]) -> Result<Receipt, Error> {
        let j = &mut self.journal;
        if j.owns() && j.status == expected && !expected.uncertain {
            let generation = expected
                .generation
                .checked_add(1)
                .ok_or(Error::Refused("generation exhausted"))?;
            j.status = Status {
                generation,
                revision: Uuid::new_v4(),
                uncertain: false,
            };
            j.departed = Some(expected);
            j.checkpoint = checkpoint;
        } else if j.owns() || j.departed != Some(expected) || j.checkpoint != checkpoint {
            return Err(Error::Refused("not the reconciled owner at this revision"));
        }
        // Sync again on retry: an earlier rename may have succeeded but not synced.
        self.save()?;
        Ok(self.journal.receipt())
    }

    /// Activate only after independently verifying the installed checkpoint digest.
    /// Repeating delivery must not reset a started run.
    ///
    /// # Errors
    /// Refuses foreign, stale or mismatched receipts and failed persistence.
    pub fn accept(mut self, receipt: &Receipt, installed: [u8; 32]) -> Result<(), Error> {
        let j = &mut self.journal;
        if j.owns() {
            if j.status.generation != receipt.generation || j.checkpoint != installed {
                return Err(Error::Refused("conflicting receipt"));
            }
        } else {
            if j.status.generation.checked_add(1) != Some(receipt.generation) {
                return Err(Error::Refused("unexpected generation"));
            }
            j.status = Status {
                generation: receipt.generation,
                revision: Uuid::new_v4(),
                uncertain: false,
            };
            j.departed = None;
            j.checkpoint = installed;
        }
        if installed != receipt.checkpoint || blake3::Hash::from(j.receipt().proof) != receipt.proof
        {
            return Err(Error::Refused("invalid transfer proof or checkpoint"));
        }
        self.save()
    }

    /// Confirm the stopped run's remote turns and pending inbox have been
    /// reconciled by the caller. Never infer this from process death alone.
    ///
    /// # Errors
    /// Refuses stale confirmations and failed persistence.
    pub fn confirm_reconciled(mut self, run: Status) -> Result<(), Error> {
        if !self.journal.owns() || self.status() != run || !run.uncertain {
            return Err(Error::Refused("not the outstanding run"));
        }
        self.journal.status = Status {
            revision: Uuid::new_v4(),
            uncertain: false,
            ..run
        };
        self.save()
    }
}

fn acquire(root: &Path, mode: HubMode) -> Result<Option<Peer>, Error> {
    match fs::symlink_metadata(root.join(DIRECTORY)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
        Ok(m) if !m.is_dir() => return Err(Error::Refused("invalid ownership directory")),
        Ok(_) => {}
    }
    let mut peer = Peer::open(root, mode)?;
    if !peer.journal.owns() {
        return Err(Error::Refused("waiting for peer handoff"));
    }
    if peer.status().uncertain {
        return Err(Error::Refused("reconcile the previous run first"));
    }
    peer.journal.status.uncertain = true;
    peer.journal.status.revision = Uuid::new_v4();
    peer.save()?;
    Ok(Some(peer))
}

pub(crate) async fn admit(root: PathBuf, mode: HubMode) -> anyhow::Result<()> {
    if let Some(peer) = tokio::task::spawn_blocking(move || acquire(&root, mode)).await?? {
        // Detached turns can outlive UiSession, even on cancellation. A paired
        // dispatcher is process-scoped: require process exit before recovery.
        static DISPATCHER: std::sync::OnceLock<Peer> = std::sync::OnceLock::new();
        DISPATCHER
            .set(peer)
            .map_err(|_| Error::Refused("already hosting a paired hub"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[tokio::test]
async fn session_cannot_start_on_either_side_of_an_unacknowledged_handoff() {
    use crate::session::{start, SessionOptions};
    let local = tempfile::tempdir().unwrap();
    let cloud = tempfile::tempdir().unwrap();
    pair(local.path(), cloud.path()).unwrap();
    let source = Peer::open(local.path(), HubMode::Local).unwrap();
    let before = source.status();
    let _lost = source.depart(before, [42; 32]).unwrap();
    for (root, mode) in [
        (local.path(), HubMode::Local),
        (cloud.path(), HubMode::Cloud),
    ] {
        let options = SessionOptions {
            dir: Some(root.into()),
            mode,
            provider: "mock".into(),
            ..SessionOptions::default()
        };
        let Err(error) = start(&options, None).await else {
            panic!("a standby started dispatching");
        };
        assert!(matches!(
            error.downcast_ref::<Error>(),
            Some(Error::Refused("waiting for peer handoff"))
        ));
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    }
}
