//! Recalling a placed agent from its machine.

use std::sync::Arc;
use std::time::Duration;

use crate::{names, BootReporter, BootStage, CloudError, CloudResult};
use aura_core_types::time::{format_duration, now_ms};
use aura_core_types::{AgentId, Placement, PlacementPayload};

use super::node_client::NodeClient;
use super::store::record_placement;

use super::{CloudHub, PatchOutcome, PlacedAgent, PullOutcome};
use crate::fleet::{Ended, KeptMachine, MachineEnd};

type ArchiveGuard<'a> = (&'a super::ArchiveAttempt, &'a (dyn Fn() -> bool + Sync));

impl CloudHub {
    /// Resume a reserved managed archive while the registry still agrees.
    /// # Errors
    /// A changed archive, unavailable machine or incomplete copy stays placed.
    pub async fn recall_archive(
        &self,
        attempt: &super::ArchiveAttempt,
        archived: impl Fn() -> bool + Sync,
        boot: &BootReporter,
    ) -> CloudResult<PullOutcome> {
        self.recall_checked(
            attempt.agent,
            "agent archived",
            boot,
            Some((attempt, &archived)),
        )
        .await
    }

    /// Bring `agent`'s single writer back here: seal it on its node,
    /// copy the rest of its record, pull its work into the project and
    /// destroy the machine, showing each step on `boot`.
    ///
    /// # Errors
    ///
    /// When the node can't be sealed or its record can't be copied; the
    /// agent then stays placed. [`CloudError::Unreachable`] when no route
    /// reaches the machine at all: [`Self::recall_anyway`] moves it
    /// without the copy, once the user accepted what that loses.
    pub async fn recall(
        &self,
        agent: AgentId,
        reason: &str,
        boot: &BootReporter,
    ) -> CloudResult<PullOutcome> {
        self.recall_checked(agent, reason, boot, None).await
    }

    async fn recall_checked(
        &self,
        agent: AgentId,
        reason: &str,
        boot: &BootReporter,
        archive: Option<ArchiveGuard<'_>>,
    ) -> CloudResult<PullOutcome> {
        let transfer = self.begin_transfer(agent)?;
        if let Some((attempt, archived)) = archive {
            self.check_archive(attempt, archived, false)?;
            if attempt.verified {
                self.end_verified(attempt, archived).await?;
                return Ok(PullOutcome::patch_only(PatchOutcome::Empty));
            }
            self.archive_source(attempt).await?;
            self.check_archive(attempt, archived, false)?;
        }
        let hex = agent.to_hex();
        let Some(placed) = self.placements.lock().agents.get(&hex).cloned() else {
            return Ok(PullOutcome::patch_only(PatchOutcome::Empty));
        };
        boot.fact("machine", placed.machine.clone());
        boot.fact("project folder", placed.project_dir.display().to_string());
        if let Some(refused) = self.machine_to_recall(agent, &placed, boot).await? {
            if self.managed_fleet() {
                return Err(refused);
            }
            drop(transfer);
            return self.recall_refused(agent, &placed, &refused, boot).await;
        }
        boot.plan(&[
            BootStage::Seal,
            BootStage::CopyRecord,
            BootStage::PullChanges,
            BootStage::Destroy,
        ]);
        if let Some((attempt, archived)) = archive {
            self.check_archive(attempt, archived, true)?;
        }
        let outcome = self.copy_sealed(agent, &placed, boot, archive).await?;
        // Keep local execution fenced until the source machine's end is
        // acknowledged. A failed or interrupted destroy must not publish
        // the member as local on the next boot.
        if let Some((attempt, archived)) = archive {
            self.end_verified(attempt, archived).await?;
        } else {
            self.destroy_recalled(&hex, &placed, (reason, MachineEnd::Destroy), boot)
                .await?;
            self.forget_placement(&hex, &placed.project)?;
        }
        Ok(outcome)
    }

    /// Until teardown starts the cloud placement is authoritative. Undo
    /// only our own seal while the transfer guard still fences local runs.
    async fn copy_sealed(
        &self,
        agent: AgentId,
        placed: &PlacedAgent,
        boot: &BootReporter,
        archive: Option<ArchiveGuard<'_>>,
    ) -> CloudResult<PullOutcome> {
        let id = archive.map_or_else(uuid::Uuid::new_v4, |(a, _)| a.seal);
        let (node, sealed) = boot
            .run(BootStage::Seal, self.seal_reaching(agent, placed, id, boot))
            .await?;
        let copy = async {
            boot.fact("sealed at", format!("entry {}", sealed.head_seq));
            boot.run(
                BootStage::CopyRecord,
                self.copy_rest(&node, agent, sealed.head_seq, boot),
            )
            .await?;
            let outcome = boot
                .run(
                    BootStage::PullChanges,
                    self.pull_back(&node, &agent.to_hex(), placed, boot),
                )
                .await?;
            if let Some((attempt, archived)) = archive {
                self.archive_source(attempt).await?;
                self.check_archive(attempt, archived, true)?;
            }
            self.record_home(placed, archive)?;
            Ok(outcome)
        }
        .await;
        if let Err(err) = &copy {
            if let Err(rollback) = node.release_recall(agent, id).await {
                return Err(CloudError::io(
                    "recall rollback",
                    std::io::Error::other(format!(
                        "{err}; could not release the cloud writer: {rollback}"
                    )),
                ));
            }
        }
        copy
    }

    fn record_home(
        &self,
        placed: &PlacedAgent,
        archive: Option<ArchiveGuard<'_>>,
    ) -> CloudResult<()> {
        let record = || {
            record_placement(
                &self.ledger,
                &names::machine_ledger(&placed.zns),
                &PlacementPayload::new(
                    Placement::Cloud,
                    Placement::Local,
                    Some(placed.machine.clone()),
                ),
            )
            .map(|_| ())
        };
        if let Some((attempt, _)) = archive {
            self.mark_verified(attempt, record)?;
        } else {
            record()?;
        }
        Ok(())
    }

    /// Take back `agent`'s machine to recall it from. Returns the
    /// provider's refusal when it refuses the machine for good.
    ///
    /// # Errors
    /// When the machine can't be taken back otherwise.
    async fn machine_to_recall(
        &self,
        agent: AgentId,
        placed: &PlacedAgent,
        boot: &BootReporter,
    ) -> CloudResult<Option<CloudError>> {
        match self.existing_machine(&agent.to_hex(), boot).await {
            Ok(Some(_)) => Ok(None),
            Ok(None) => Err(self.unreachable(agent, placed, "machine could not be adopted")),
            Err(err) if super::adoption::refused_for_good(&err) => Ok(Some(err)),
            Err(err) => Err(err),
        }
    }

    /// [`Self::recall`] of `agent` from `placed`'s machine, which the
    /// provider refuses for good (`err`): nothing on it can ever be copied,
    /// so the copy here is all there is. The placement is retained for
    /// recovery ([`Self::use_local_copy`]).
    async fn recall_refused(
        &self,
        agent: AgentId,
        placed: &PlacedAgent,
        err: &CloudError,
        boot: &BootReporter,
    ) -> CloudResult<PullOutcome> {
        boot.log(
            BootStage::Connect,
            true,
            format!(
                "{} is refused ({err}); using the copy on this computer",
                placed.machine
            ),
        );
        self.use_local_copy(agent).await?;
        Ok(PullOutcome::patch_only(PatchOutcome::Empty))
    }

    /// The changes saved at `hex`'s last sleep, applied to the project;
    /// without any, its unsynced work is lost because of `why`.
    pub(super) async fn saved_or_lost(
        &self,
        hex: &str,
        placed: &PlacedAgent,
        why: &str,
        boot: &BootReporter,
    ) -> CloudResult<PatchOutcome> {
        match self.saved_patch(hex) {
            Some(saved) => {
                boot.fact(
                    "changes from",
                    format!(
                        "its last sleep, {} ago",
                        format_duration(now_ms().saturating_sub(saved.saved_ms) / 1000)
                    ),
                );
                self.apply_patch(
                    hex,
                    &placed.project_dir,
                    &saved.patch.patch,
                    saved.patch.files,
                )
                .await
            }
            None => Ok(PatchOutcome::Saved {
                path: self.home.join(hex),
                reason: format!("{why}; its unsynced work is lost"),
            }),
        }
    }

    /// Copy the rest of `agent`'s record from its sealed node, up to
    /// `sealed_head`.
    async fn copy_rest(
        &self,
        node: &NodeClient,
        agent: AgentId,
        sealed_head: u64,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let copied = self.mirror_from(node, agent).await?;
        boot.fact("copied", format!("{copied} new entries"));
        let local = self
            .store
            .get_head_seq(agent)
            .map_err(|e| CloudError::io("read record", std::io::Error::other(e.to_string())))?;
        boot.progress(BootStage::CopyRecord, local.min(sealed_head), sealed_head);
        if local < sealed_head {
            return Err(CloudError::Node {
                node: node.node().to_string(),
                op: "recall",
                message: format!("copied up to {local} of {sealed_head} entries"),
            });
        }
        // The whole session and its runs, so the agent resumes here
        // with its tool calls; without them it resumes from the record.
        match self.copy_session(node, agent).await {
            Ok(true) => boot.fact("session", "copied"),
            Ok(false) => {}
            Err(err) => {
                tracing::warn!(agent = %agent.to_hex(), error = %err, "could not copy the session checkpoint");
            }
        }
        if let Err(err) = self.copy_traces(node, agent).await {
            tracing::warn!(agent = %agent.to_hex(), error = %err, "could not copy the trace runs");
        }
        Ok(())
    }

    /// Pull the recalled agent's changes and commits into the project.
    async fn pull_back(
        &self,
        node: &NodeClient,
        hex: &str,
        placed: &PlacedAgent,
        boot: &BootReporter,
    ) -> CloudResult<PullOutcome> {
        let changes = node.patch().await?;
        let commits = if self.managed_fleet() {
            self.recall_managed_commits(hex, placed, node).await?
        } else {
            self.fetch_commits(hex, placed).await
        };
        if commits.kept_any() {
            return Err(CloudError::io(
                "recall commits",
                std::io::Error::other(commits.describe().unwrap_or_default()),
            ));
        }
        let patch = self
            .apply_patch(hex, &placed.project_dir, &changes.patch, changes.files)
            .await?;
        if let PatchOutcome::Applied { files } = &patch {
            for file in files {
                boot.log(BootStage::PullChanges, false, format!("M {file}"));
            }
        }
        boot.fact("changes", patch.describe());
        if let Some(report) = commits.describe() {
            let kept = commits.kept_any();
            boot.log(BootStage::PullChanges, kept, report.clone());
            boot.fact("commits", report);
        }
        Ok(PullOutcome { patch, commits })
    }

    /// End the recalled agent's machine as `end` says: destroyed with its
    /// usage settled, or kept for recovery.
    pub(super) async fn destroy_recalled(
        &self,
        hex: &str,
        placed: &PlacedAgent,
        (reason, end): (&str, MachineEnd),
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let ended = boot
            .run(BootStage::Destroy, async {
                Ok::<_, CloudError>(self.fleet.end(hex, reason, end).await)
            })
            .await?;
        match ended {
            Ok(Ended::Destroyed(Some(id))) => {
                let fleet = Arc::clone(&self.fleet);
                let ledger = names::machine_ledger(&placed.zns);
                let machine = placed.machine.clone();
                tokio::spawn(async move {
                    fleet
                        .settle_usage(&id, &machine, &ledger, 6, Duration::from_secs(300))
                        .await;
                });
            }
            Ok(Ended::Destroyed(None)) => {}
            Ok(Ended::Kept(kept)) => {
                let note = kept_note(&kept);
                boot.log(BootStage::Destroy, false, note.clone());
                boot.fact("kept for recovery", note);
            }
            Err(err) => {
                return Err(err);
            }
        }
        Ok(())
    }

    pub(super) fn forget_placement(&self, hex: &str, project: &str) -> CloudResult<()> {
        {
            let mut placements = self.placements.lock();
            let allocation = placements.allocations.remove(hex);
            let intent = placements.archives.remove(hex);
            let removed = placements.agents.remove(hex);
            if let Err(err) = self.write_placements(&placements) {
                if let Some(original) = allocation {
                    placements.allocations.insert(hex.to_owned(), original);
                }
                if let Some(attempt) = intent {
                    placements.archives.insert(hex.to_owned(), attempt);
                }
                if let Some(placed) = removed {
                    placements.agents.insert(hex.to_owned(), placed);
                }
                return Err(err);
            }
        }
        self.forget_saved_patch(hex);
        self.clear_runtime_placement(hex, project);
        Ok(())
    }

    pub(super) fn clear_runtime_placement(&self, hex: &str, project: &str) {
        if let Ok(agent) = AgentId::from_hex(hex) {
            self.sync.lock().remove(&agent);
        }
        self.directory.remove(hex);
        self.send_directories(project);
        if let Some(link) = self.links.lock().remove(hex) {
            link.stop.cancel();
        }
        self.tracks.lock().remove(hex);
        self.forget_quiet(hex);
    }
}

/// What the console says of a machine kept for recovery.
pub(super) fn kept_note(kept: &KeptMachine) -> String {
    let until = i64::try_from(kept.until_ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map_or_else(
            || "its window ends".to_string(),
            |at| at.format("%Y-%m-%d %H:%M UTC").to_string(),
        );
    format!(
        "kept, hibernated, as {} until {until}: `recover_work` can save its work",
        kept.name
    )
}
