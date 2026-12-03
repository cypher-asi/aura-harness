//! Resuming a project build a closed hub left behind.
//!
//! A hub that closes mid-build ends its build: boxd kills the command
//! running on the builder, and the builder stays, with what the build had
//! done, until its delete-after. The project's next build on the base is
//! made on it instead of on a new builder: this install's builder for the
//! project, made from the base as it is now, up or asleep. Its
//! delete-after is set again and its workspace moved to the build commit
//! as a build on the project's last snapshot does, so cargo carries on
//! from what it had compiled. A resumed build that fails is made again on
//! a new builder (`project.rs`).
//!
//! ## Invariant
//!
//! A builder one of this hub's builds is on is never resumed by another:
//! every build marks its builder busy until it is done with it ([`Busy`]).

use std::collections::HashSet;

use aura_core_types::VmSource;

use super::{SnapshotBuilder, SnapshotRecord, BUILDER_TTL_SECS};
use crate::boot::{human_bytes, BootReporter, BootStage};
use crate::boxd::CALL_TIMEOUT;
use crate::error::CloudResult;
use crate::machine_up::await_up;
use crate::names::{LABEL_INSTALL, LABEL_PROJECT, LABEL_ROLE, ROLE_BUILDER};
use crate::provider::{MachineInfo, MachineStatus};

/// The builders this hub's builds are on.
pub(super) type BusyBuilders = parking_lot::Mutex<HashSet<String>>;

/// A builder one of this hub's builds is on, until dropped.
pub(super) struct Busy<'a> {
    builders: &'a BusyBuilders,
    name: String,
}

impl<'a> Busy<'a> {
    /// Mark `name` busy; `None` when a build is on it already.
    pub(super) fn mark(builders: &'a BusyBuilders, name: &str) -> Option<Self> {
        builders.lock().insert(name.to_string()).then(|| Self {
            builders,
            name: name.to_string(),
        })
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.builders.lock().remove(&self.name);
    }
}

/// A builder a closed hub left mid-build, kept for one build.
pub(super) struct LeftBuilder<'a> {
    pub(super) machine: MachineInfo,
    _busy: Busy<'a>,
}

impl SnapshotBuilder {
    /// The builder a closed hub left mid-way through a build of
    /// `project_id`'s snapshot on `base`, marked busy: the newest of this
    /// install's that is up or asleep and that no build of this hub is
    /// on. `None` when there is none, or boxd can't list them.
    pub(super) async fn left_behind(
        &self,
        project_id: &str,
        base: &SnapshotRecord,
    ) -> Option<LeftBuilder<'_>> {
        let selector = [
            format!("{LABEL_INSTALL}={}", self.install),
            format!("{LABEL_ROLE}={ROLE_BUILDER}"),
            format!("{LABEL_PROJECT}={project_id}"),
        ];
        let listed = match self.provider.list(&selector).await {
            Ok(listed) => listed,
            Err(err) => {
                tracing::debug!(project = project_id, error = %err, "couldn't list the builders left behind");
                return None;
            }
        };
        let mut left: Vec<MachineInfo> = listed
            .into_iter()
            .filter(|machine| made_from(machine, base) && resumable(&machine.status))
            .collect();
        left.sort_by_key(|machine| std::cmp::Reverse(machine.created_ms));
        left.into_iter().find_map(|machine| {
            let busy = Busy::mark(&self.busy, &machine.name)?;
            Some(LeftBuilder {
                machine,
                _busy: busy,
            })
        })
    }

    /// `left` ready to build on: its delete-after set again, woken when
    /// asleep, and up. Destroyed when it can't be.
    pub(super) async fn resume_builder(
        &self,
        left: MachineInfo,
        boot: &BootReporter,
    ) -> CloudResult<MachineInfo> {
        tracing::info!(builder = %left.name, "resuming a snapshot build a closed hub left behind");
        boot.log(
            BootStage::Snapshot,
            false,
            format!("resuming builder machine {}, left mid-build", left.name),
        );
        let ready = async {
            self.provider
                .set_delete_after(&left.name, BUILDER_TTL_SECS)
                .await?;
            if left.status != MachineStatus::Running {
                boot.wait(
                    BootStage::Snapshot,
                    format!("boxd is waking builder machine {}", left.name),
                    Some(CALL_TIMEOUT),
                    self.provider.wake(&left.name),
                )
                .await?;
            }
            await_up(
                self.provider.as_ref(),
                &left.name,
                BootStage::Snapshot,
                boot,
            )
            .await
        }
        .await;
        if let Err(err) = ready {
            if let Err(gone) = self.provider.destroy(&left.name).await {
                tracing::warn!(builder = %left.name, error = %gone, "could not destroy a builder left behind that can't be resumed");
            }
            return Err(err);
        }
        boot.fact(
            "builder",
            format!(
                "{} ({} vCPU, {}), resumed: a closed hub left it mid-build",
                left.name,
                left.vcpu,
                human_bytes(left.memory_bytes)
            ),
        );
        Ok(left)
    }
}

/// Whether `machine` was made from `base` as it is now: at its version,
/// or after it was built when boxd doesn't say which.
fn made_from(machine: &MachineInfo, base: &SnapshotRecord) -> bool {
    match &machine.source {
        Some(VmSource::Snapshot { name, version }) if *name == base.name => match version {
            Some(version) => u64::from(*version) == base.version,
            None => machine.created_ms > base.built_ms,
        },
        _ => false,
    }
}

/// Whether a builder in `status` can be built on: up, or asleep with its
/// disk.
fn resumable(status: &MachineStatus) -> bool {
    matches!(
        status,
        MachineStatus::Running
            | MachineStatus::Standby
            | MachineStatus::Hibernated
            | MachineStatus::Stopped
    )
}
