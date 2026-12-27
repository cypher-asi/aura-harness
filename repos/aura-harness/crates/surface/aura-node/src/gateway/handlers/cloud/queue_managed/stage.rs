//! Install the entire journal before a processor can see it. A failed
//! stage never reopens or overwrites a previous clone's queue.

use super::super::queue;
use super::{bad, conflict, internal, ApiResult, ManagedRunner};
use aura_exec_merge_queue::forge::{origin_slug, GhForge};
use aura_exec_merge_queue::lease::{LeaseRecord, LeaseTimes, RemoteLease};
use aura_exec_merge_queue::runner::{CheckConfinement, QueueRunner, RunnerPage, RunnerSpec};
use aura_exec_merge_queue::{
    describe_target, MergeEntry, MergeStatus, Paused, QueueState, QueueStore, RepoPaths,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::OwnedMutexGuard;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Journal {
    owner: String,
    next_seq: u64,
    entries: Vec<MergeEntry>,
    // Missing isn't an instruction to resume a paused queue.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    paused: Option<Paused>,
}

impl ManagedRunner {
    fn spec(&self, workspace: &Path) -> RunnerSpec {
        RunnerSpec {
            repo: workspace.join("queue/repo"),
            work: workspace.join("queue/work"),
            remote: "origin".into(),
            owner: format!("runner:{}", self.name),
            repository_id: Some(self.repository_id),
            checks: CheckConfinement::Jail,
        }
    }
}

impl Journal {
    fn validate(&self) -> ApiResult<()> {
        if !self
            .owner
            .strip_prefix("hub:")
            .is_some_and(|host| !host.trim().is_empty())
        {
            return Err(bad("expected hub owner"));
        }
        if self
            .entries
            .iter()
            .any(|entry| entry.status == MergeStatus::Running)
        {
            return Err(conflict("journal has a running entry"));
        }
        if self
            .entries
            .iter()
            .any(|e| !e.status.is_finished() && e.remote.as_deref() != Some("origin"))
        {
            return Err(conflict("pending entries must be pushed to origin"));
        }
        Ok(())
    }

    fn state(self) -> QueueState {
        QueueState {
            entries: self.entries,
            paused: self.paused,
            next_seq: self.next_seq,
            ..QueueState::default()
        }
    }

    async fn verify_saved(self, dir: PathBuf) -> ApiResult<()> {
        let path = dir.join(aura_exec_merge_queue::QUEUE_FILE);
        let bytes = tokio::fs::read(path).await.map_err(internal)?;
        if serde_json::from_slice::<QueueState>(&bytes).map_err(internal)? != self.state() {
            return Err(conflict("runner requires a fresh clone"));
        }
        Ok(())
    }

    fn install(self, dir: PathBuf) -> ApiResult<()> {
        let mut ids = std::collections::HashSet::new();
        // History may have been cleared, so the visible IDs alone aren't
        // enough to prevent re-use of IDs already issued by this queue.
        let next_seq = self.next_seq;
        if next_seq == 0 || next_seq == u64::MAX {
            return Err(bad("invalid journal sequence"));
        }
        for entry in &self.entries {
            if !ids.insert(&entry.id) {
                return Err(bad("duplicate journal entry id"));
            }
            let next = entry
                .id
                .seq()
                .and_then(|n| n.checked_add(1))
                .ok_or_else(|| bad("invalid journal entry id"))?;
            if next_seq < next {
                return Err(bad("journal sequence precedes an existing entry"));
            }
        }
        // Atomically reserve a fresh queue directory, even when the
        // journal is empty. Never recover or discard an old queue.
        std::fs::create_dir(&dir).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => conflict("runner requires a fresh clone"),
            _ => internal(e),
        })?;
        QueueStore::new(dir).save(&self.state()).map_err(internal)
    }
}

async fn verify_hub(lease: &RemoteLease, owner: &str, epoch: u64) -> ApiResult<()> {
    require_live(lease.peek().await.map_err(internal)?, owner, epoch)
}

fn require_live(record: Option<LeaseRecord>, owner: &str, epoch: u64) -> ApiResult<()> {
    if !record.is_some_and(|r| r.owner == owner && r.epoch == epoch && r.expires_at > Utc::now()) {
        return Err(conflict("hub no longer holds the requested live lease"));
    }
    Ok(())
}

async fn destination(
    identity: &ManagedRunner,
    image: &Path,
) -> ApiResult<(RunnerSpec, RepoPaths, GhForge)> {
    // Git reports the physical .git directory even when the clone was
    // created through /workspace. Resolve only the trusted image alias,
    // never a link supplied inside the checkout or its queue directory.
    let workspace = super::super::image_workspace(image).await;
    let spec = identity.spec(&workspace);
    let repo = RepoPaths::of(&spec.repo).await.map_err(internal)?;
    if repo.top != spec.repo
        || repo.common != spec.repo.join(".git")
        || describe_target(&spec.repo).await.setting.as_deref() != Some(identity.target.as_str())
    {
        return Err(conflict("wrong managed clone or target"));
    }
    let slug = origin_slug(&spec.repo)
        .await
        .filter(|slug| slug.to_string().eq_ignore_ascii_case(&identity.repository))
        .ok_or_else(|| conflict("wrong managed repository"))?;
    let forge = GhForge::new(slug).with_runner_destination(
        spec.repo.clone(),
        spec.remote.clone(),
        identity.repository_id,
    );
    Ok((spec, repo, forge))
}

impl Journal {
    fn receipt(&self, epoch: u64) -> ApiResult<blake3::Hash> {
        let bytes = serde_json::to_vec(&(epoch, self)).map_err(internal)?;
        Ok(blake3::hash(&bytes))
    }
}

pub(super) async fn stage(
    mut slot: OwnedMutexGuard<Option<Arc<QueueRunner>>>,
    identity: &ManagedRunner,
    epoch: u64,
    journal: Journal,
) -> ApiResult<RunnerPage> {
    journal.validate()?;
    let next = epoch
        .checked_add(1)
        .ok_or_else(|| bad("lease epoch overflow"))?;
    let (spec, repo, forge) = destination(identity, Path::new("/")).await?;
    let times = LeaseTimes::default();
    let lease = RemoteLease::new(spec.repo.clone(), &spec.remote, &spec.owner, times);
    let owner = journal.owner.clone();
    verify_hub(&lease, &owner, epoch).await?;
    let receipt = journal.receipt(epoch)?;
    if let Some(previous) = identity.staged.get() {
        if previous != &receipt {
            return Err(conflict("runner already staged"));
        }
        if let Some(runner) = slot.as_ref() {
            return Ok(runner.page(0).await);
        }
        // A failed start may have left files. Refuse even a matching
        // request unless the saved state is still exactly our input.
        journal.verify_saved(repo.queue_dir()).await?;
    } else {
        if slot.is_some() {
            return Err(conflict("runner already staged"));
        }
        tokio::task::spawn_blocking(move || journal.install(repo.queue_dir()))
            .await
            .map_err(internal)??;
        identity
            .staged
            .set(receipt)
            .map_err(|_| conflict("runner already staged"))?;
    }
    // Standby also verifies the immutable GitHub repository ID. It can
    // renew only after the hub explicitly transfers the successor epoch.
    let started = QueueRunner::standby(spec, Some(Arc::new(forge)), times, next)
        .await
        .map_err(internal)?;
    // Once the processor exists, finish hosting or stop it even if the
    // client disconnects or the request deadline expires mid-verification.
    tokio::spawn(async move {
        if let Err(error) = verify_hub(&lease, &owner, epoch).await {
            started.stop().await;
            return Err(error);
        }
        Ok(queue::host(&mut slot, started).await)
    })
    .await
    .map_err(internal)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(unix)]
    mod checkout;

    #[test]
    fn staging_requires_a_live_matching_hub_not_the_takeover_skew_margin() {
        let mut lease = LeaseRecord {
            owner: "hub:a".into(),
            epoch: 7,
            expires_at: Utc::now() + chrono::Duration::minutes(1),
        };
        assert!(require_live(None, "hub:a", 7).is_err());
        assert!(require_live(Some(lease.clone()), "hub:b", 7).is_err());
        assert!(require_live(Some(lease.clone()), "hub:a", 8).is_err());
        assert!(require_live(Some(lease.clone()), "hub:a", 7).is_ok());
        lease.expires_at = Utc::now() - chrono::Duration::seconds(1);
        assert!(require_live(Some(lease), "hub:a", 7).is_err());
    }

    #[tokio::test]
    async fn only_the_same_epoch_owner_and_unchanged_journal_can_recover() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("aura");
        let journal = |owner: &str| Journal {
            owner: owner.into(),
            next_seq: 42,
            entries: vec![],
            paused: None,
        };
        let key = journal("hub:a").receipt(80).unwrap();
        assert_ne!(key, journal("hub:b").receipt(80).unwrap());
        assert_ne!(key, journal("hub:a").receipt(81).unwrap());
        journal("hub:a").install(path.clone()).unwrap();
        journal("hub:a").verify_saved(path.clone()).await.unwrap();
        let mut changed = journal("hub:a");
        changed.next_seq += 1;
        assert!(changed.verify_saved(path.clone()).await.is_err());
        assert_eq!(QueueStore::new(path).load().unwrap().0.next_seq, 42);
    }

    #[test]
    fn fresh_journal_keeps_pause_order_history_and_ids_without_replacing_old_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("aura");
        let now = Utc::now();
        let data = json!({
            "owner": "hub:test",
            "next_seq": 42,
            "paused": {"by":"user","reason":"hold","since":now},
            "entries": [
                {"id":"q7","branch":"a","head":"a1","status":"failed","enqueued_at":now},
                {"id":"q2","branch":"b","head":"b1","status":"queued","enqueued_at":now}
            ]
        });
        let journal: Journal = serde_json::from_value(data).unwrap();
        let expected = journal.entries.clone();
        journal.install(path.clone()).unwrap();
        let empty = Journal {
            owner: "hub:test".into(),
            next_seq: 1,
            entries: Vec::new(),
            paused: None,
        };
        assert!(empty.install(path.clone()).is_err());
        let (saved, _) = QueueStore::new(path).load().unwrap();
        assert_eq!(saved.entries, expected);
        assert_eq!(saved.next_seq, 42);
        assert_eq!(saved.paused.unwrap().reason, "hold");
    }
}
