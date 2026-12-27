//! A pending request is neither a restart preference nor a lease. Keep it
//! outside the checkout, scoped to one OS user, queue, account and destination.
//! A nonblocking file lock serializes desktop sessions, including cancellation.
//! Consume before provisioning: an ambiguous stage must never be replayed.
use super::{cloud, start::repo_of, MergeQueue, PollJob, RunnerHook};
use aura_engine_cloud::github::RepoRef;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use tokio::fs;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Intent {
    account: String,
    repo: RepoRef,
    target: String,
    expires: DateTime<Utc>,
}

impl Intent {
    pub(super) fn matches(
        &self,
        account: &str,
        repo: &RepoRef,
        target: &str,
        now: DateTime<Utc>,
    ) -> bool {
        self.account == account && self.repo == *repo && self.target == target && self.expires > now
    }
}

pub(super) struct Slot {
    path: PathBuf,
    lock: std::fs::File,
}

impl Drop for Slot {
    fn drop(&mut self) {
        // Git children may briefly inherit the descriptor across fork.
        // Unlock now so a competing session can acquire it immediately.
        if let Err(error) = self.lock.unlock() {
            tracing::warn!(%error, "Could not unlock the desktop handoff");
        }
    }
}

impl Slot {
    async fn acquire(path: PathBuf) -> Result<Self, String> {
        let dir = path.parent().ok_or("missing intent directory")?;
        fs::create_dir_all(dir).await.map_err(|e| io_error(&e))?;
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))
            .await
            .map_err(|e| io_error(&e))?
            .into_std()
            .await;
        file.try_lock()
            .map_err(|e| format!("cannot lock desktop handoff; retry: {e}"))?;
        Ok(Self { path, lock: file })
    }

    async fn save(&self, intent: &Intent) -> Result<(), String> {
        let bytes = serde_json::to_vec(intent).map_err(|e| e.to_string())?;
        let tmp = self.path.with_extension("tmp");
        fs::write(&tmp, bytes).await.map_err(|e| io_error(&e))?;
        fs::rename(tmp, &self.path).await.map_err(|e| io_error(&e))
    }

    async fn read(&self) -> Result<Option<Intent>, String> {
        match fs::metadata(&self.path).await {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_error(&e)),
            Ok(meta) if meta.len() > 8192 => return Err("oversized desktop handoff".into()),
            Ok(_) => {}
        }
        let bytes = fs::read(&self.path).await.map_err(|e| io_error(&e))?;
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("invalid desktop handoff: {e}"))
    }

    pub(super) async fn clear(&self) -> Result<(), String> {
        match fs::remove_file(&self.path).await {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other.map_err(|e| io_error(&e)),
        }
    }
}

fn io_error(e: &std::io::Error) -> String {
    format!("desktop handoff storage: {e}")
}

fn path(root: &Path, key: &str) -> PathBuf {
    root.join("aura/queue-handoffs")
        .join(blake3::hash(key.as_bytes()).to_hex().as_str())
}

impl RunnerHook {
    fn intent_path(&self) -> Result<PathBuf, String> {
        #[cfg(test)]
        let root = Path::new(&self.key)
            .parent()
            .ok_or("no test data directory")?
            .to_owned();
        #[cfg(not(test))]
        let root = dirs::data_local_dir().ok_or("no local desktop data directory")?;
        Ok(path(&root, &self.key))
    }

    pub(super) async fn lock_intent(&self) -> Result<Slot, String> {
        Slot::acquire(self.intent_path()?).await
    }

    pub(super) async fn replace_intent(&self) -> Result<Slot, String> {
        let slot = self.lock_intent().await?;
        slot.clear().await?;
        Ok(slot)
    }

    pub(super) async fn defer(
        &self,
        slot: &Slot,
        account: Option<String>,
        repo: RepoRef,
        target: String,
    ) -> Result<aura_exec_merge_queue::lease::LeaseSeen, String> {
        if !self.gate.load(Ordering::SeqCst) {
            return Err("local admission closed; inspect ownership".into());
        }
        let account = account.ok_or("no signed-in managed account")?;
        slot.save(&Intent {
            account,
            repo,
            target,
            expires: Utc::now() + chrono::Duration::minutes(30),
        })
        .await?;
        Err("cloud handoff pending for up to 30 minutes; waiting for the desktop lease and an idle queue".into())
    }

    pub(super) async fn reconcile(&self, job: &PollJob) -> Result<(), String> {
        // After Git transferred the lease the local gate is closed and the
        // intent is gone. Only the original peer can finish that switch.
        if self.awaiting_verification() {
            if let Some(cloud) = cloud() {
                self.reconcile_page(job, &cloud, cloud.runner_account())
                    .await?;
            }
            return Ok(());
        }
        self.reconcile_with(
            &job.queue,
            &job.quit,
            async || {
                let cloud = cloud()?;
                let account = cloud.runner_account()?;
                Some((cloud, account, repo_of(job).await?, job.target.target()))
            },
            async |cloud, generation, slot, intent| {
                self.retry_managed(job, &cloud, generation, slot, intent)
                    .await
            },
        )
        .await
    }

    async fn reconcile_with<C>(
        &self,
        queue: &MergeQueue,
        quit: &tokio_util::sync::CancellationToken,
        destination: impl AsyncFnOnce() -> Option<(C, String, RepoRef, String)>,
        retry: impl AsyncFnOnce(C, u64, &Slot, &Intent) -> Result<(), String>,
    ) -> Result<(), String> {
        if !self.gate.load(Ordering::SeqCst) || !self.lease.holds().await || quit.is_cancelled() {
            return Ok(());
        }
        let path = self.intent_path()?;
        if !fs::try_exists(&path).await.map_err(|e| io_error(&e))? {
            return Ok(());
        }
        let generation = self.stop_generation.load(Ordering::SeqCst);
        let _operation = self.operation.lock().await;
        let slot = Slot::acquire(path).await?;
        let Some(intent) = slot.read().await? else {
            return Ok(());
        };
        let Some((cloud, account, repo, target)) = destination().await else {
            return Ok(());
        };
        if !intent.matches(&account, &repo, &target, Utc::now()) {
            if intent.expires <= Utc::now() {
                slot.clear().await?;
            }
            return Ok(());
        }
        if self.unresolved_transfer().await
            || quit.is_cancelled()
            || !self.gate.load(Ordering::SeqCst)
            || !self.lease.holds().await
            || !queue.drain_for(std::time::Duration::from_secs(10))
        {
            return Ok(());
        }
        let result = retry(cloud, generation, &slot, &intent).await;
        queue.drain_for(std::time::Duration::ZERO);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::hook_in;
    use super::*;

    fn request() -> Intent {
        Intent {
            account: "account".into(),
            repo: RepoRef {
                owner: "group".into(),
                name: "project".into(),
            },
            target: "main".into(),
            expires: DateTime::from_timestamp(2_000_000_000, 0).unwrap(),
        }
    }

    #[tokio::test]
    async fn pending_survives_restart_but_not_a_stop_or_competing_switch() {
        let dir = tempfile::tempdir().unwrap();
        let (requester, _) = hook_in(dir.path());
        let (holder, _) = hook_in(dir.path());
        let request = request();
        let writer = requester.replace_intent().await.unwrap();
        writer.save(&request).await.unwrap();
        assert!(holder.replace_intent().await.is_err());
        drop(writer);
        drop(requester);
        let path = holder.intent_path().unwrap();
        let slot = Slot::acquire(path.clone()).await.unwrap();
        assert!(slot.read().await.unwrap() == Some(request));
        drop(slot);
        holder.stop().await;
        assert!(Slot::acquire(path)
            .await
            .unwrap()
            .read()
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn failed_atomic_write_never_becomes_a_request() {
        let dir = tempfile::tempdir().unwrap();
        let slot = Slot::acquire(path(dir.path(), "queue")).await.unwrap();
        fs::create_dir(slot.path.with_extension("tmp"))
            .await
            .unwrap();
        assert!(slot.save(&request()).await.is_err());
        assert!(slot.read().await.unwrap().is_none());
        fs::write(&slot.path, b"{").await.unwrap();
        assert!(slot.read().await.is_err());
        slot.clear().await.unwrap();
        assert!(slot.read().await.unwrap().is_none());
    }

    #[test]
    fn request_never_crosses_account_origin_target_or_deadline() {
        let req = request();
        let now = req.expires - chrono::Duration::seconds(1);
        assert!(req.matches("account", &req.repo, "main", now));
        assert!(!req.matches("account", &req.repo, "main", req.expires));
        assert!(!req.matches("other", &req.repo, "main", now));
        assert!(!req.matches("account", &req.repo, "dev", now));
        let mut other = req.repo.clone();
        other.owner = "fork".into();
        assert!(!req.matches("account", &other, "main", now));
    }
}

#[cfg(test)]
mod restart_tests;
