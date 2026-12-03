//! Keeping the base and each project's snapshot current: reused while
//! the fingerprint holds and boxd still has it, built otherwise.

use std::path::Path;
use std::sync::Arc;

use aura_core_protocol::cloud::SnapshotOrigin;
use aura_core_types::time::now_ms;

use super::binary::LocalBinary;
use super::build::{Build, Step};
use super::project::Wanted;
use super::source::fingerprint_at;
use super::{
    base_fingerprint, base_packages, default_build_command, AuraBinary, SnapshotBuilder,
    SnapshotRecord, SHORT_STEP_TIMEOUT,
};
use crate::boot::BootReporter;
use crate::error::{CloudError, CloudResult};
use crate::names::{self, BASE_SNAPSHOT};
use crate::provider::MachineOrigin;

impl SnapshotBuilder {
    /// Whether `record` is current for `fingerprint` and still on boxd.
    async fn usable(
        &self,
        record: Option<&SnapshotRecord>,
        fingerprint: &str,
        boot: &BootReporter,
    ) -> CloudResult<bool> {
        match record.filter(|r| r.fingerprint == fingerprint) {
            Some(record) => self.on_boxd(record, boot).await,
            None => Ok(false),
        }
    }

    /// The base snapshot, built when missing or stale.
    ///
    /// # Errors
    ///
    /// Before any machine is made: the error the last base build refused
    /// the same binary for, [`CloudError::IncompatibleBinary`] when it
    /// needs a newer glibc than the machines have, and
    /// [`CloudError::StaleBinary`] when it says here it speaks an older
    /// node protocol than the hub. Then [`CloudError::BinaryDoesNotRun`]
    /// or [`CloudError::StaleBinary`] when the builder finds so anyway;
    /// otherwise when a build step fails.
    pub async fn ensure_base(&self) -> CloudResult<SnapshotRecord> {
        self.ensure_base_reported(&BootReporter::none()).await
    }

    /// [`Self::ensure_base`], showing a build on `boot`. The binary is
    /// read only when the base is built: a cached base needs none.
    ///
    /// # Errors
    ///
    /// As [`Self::ensure_base`].
    pub async fn ensure_base_reported(&self, boot: &BootReporter) -> CloudResult<SnapshotRecord> {
        let gate = self.gate(BASE_SNAPSHOT);
        let _building = wait_for(&gate, BASE_SNAPSHOT, boot).await;
        // Not the build itself: a new build reaches new machines before
        // their first claim (`ProvisionRequest::update_to`), so a base
        // isn't rebuilt (and every project snapshot after it) for each
        // aura change. A new node protocol does rebuild it: an older node
        // can't be claimed to be updated.
        let version = base_key(&self.aura_version, aura_core_protocol::cloud::NODE_PROTOCOL);
        let fingerprint = base_fingerprint(self.size, &version);
        let current = self.record(BASE_SNAPSHOT).await;
        if self.usable(current.as_ref(), &fingerprint, boot).await? {
            if let Some(record) = current {
                boot.fact(
                    "base image",
                    format!("{BASE_SNAPSHOT} v{} (cached)", record.version),
                );
                return Ok(record);
            }
        }
        let local = self.local_binary().await?;
        let built_with = local.as_ref().map(|local| local.digest.clone());
        let outcome: CloudResult<SnapshotRecord> = async {
            let steps = self.binary_steps(local, boot).await?;
            boot.fact(
                "base image",
                format!(
                    "{BASE_SNAPSHOT}: building ({}, aura {version})",
                    rebuild_reason(current.as_ref(), &fingerprint, false)
                ),
            );
            self.build_base((fingerprint, built_with.clone()), steps, boot)
                .await
        }
        .await;
        self.remember_binary(built_with.as_deref(), &outcome, boot);
        outcome
    }

    /// The file of the aura build machines get, when the hub uploads one.
    pub(crate) fn binary_path(&self) -> Option<std::path::PathBuf> {
        match &self.binary {
            AuraBinary::Upload(path) => Some(path.clone()),
            AuraBinary::Installed => None,
        }
    }

    /// The binary to upload, read and inspected off the async runtime;
    /// `None` when the base packages install it.
    pub(crate) async fn local_binary(&self) -> CloudResult<Option<LocalBinary>> {
        match &self.binary {
            AuraBinary::Upload(path) => {
                let path = path.clone();
                let local = tokio::task::spawn_blocking(move || LocalBinary::read(path))
                    .await
                    .map_err(|err| {
                        CloudError::io("inspect aura binary", std::io::Error::other(err))
                    })??;
                Ok(Some(local))
            }
            AuraBinary::Installed => Ok(None),
        }
    }

    /// Build the base snapshot for `fingerprint` from a fresh machine:
    /// its packages, then `steps`. Remembers and returns it.
    async fn build_base(
        &self,
        (fingerprint, aura_build): (String, Option<String>),
        steps: Vec<Step>,
        boot: &BootReporter,
    ) -> CloudResult<SnapshotRecord> {
        let origin = SnapshotOrigin {
            name: BASE_SNAPSHOT.into(),
            fingerprint: fingerprint.clone(),
            commit: None,
            built_ms: now_ms(),
        };
        let ledger = names::project_ledger("base");
        let build = Build {
            snapshot: BASE_SNAPSHOT,
            origin: MachineOrigin::Fresh,
            resume: None,
            packages: base_packages(),
            steps,
            manifest: &origin,
            project: None,
            ledger: &ledger,
        };
        let built = self.build(build, boot).await?;
        let record = SnapshotRecord {
            name: BASE_SNAPSHOT.into(),
            fingerprint,
            commit: None,
            version: built.version,
            built_ms: origin.built_ms,
            aura_build,
            warm: 0,
            crates: None,
        };
        self.store(BASE_SNAPSHOT, record.clone()).await?;
        Ok(record)
    }

    /// The project's snapshot, built when missing or stale. `force`
    /// rebuilds it anyway (the delta grew too large).
    ///
    /// # Errors
    ///
    /// When the project is not a git repository with a commit, or a
    /// build step fails.
    pub async fn ensure_project(
        self: &Arc<Self>,
        project_id: &str,
        project_dir: &Path,
        build_command: Option<&str>,
        force: bool,
    ) -> CloudResult<SnapshotRecord> {
        self.ensure_project_reported(
            project_id,
            project_dir,
            build_command,
            force,
            &BootReporter::none(),
        )
        .await
    }

    /// [`Self::ensure_project`], showing what it finds and builds on
    /// `boot`. When only the lockfiles changed since the project's last
    /// snapshot, that one is returned while the next builds in the
    /// background (`reuse.rs`).
    ///
    /// # Errors
    ///
    /// When the project is not a git repository with a commit, or a
    /// build step fails.
    pub async fn ensure_project_reported(
        self: &Arc<Self>,
        project_id: &str,
        project_dir: &Path,
        build_command: Option<&str>,
        force: bool,
        boot: &BootReporter,
    ) -> CloudResult<SnapshotRecord> {
        let base = self.ensure_base_reported(boot).await?;
        let gate = self.gate(project_id);
        let _building = wait_for(&gate, &names::project_snapshot(project_id), boot).await;
        let command =
            build_command.map_or_else(|| default_build_command(project_dir), str::to_string);
        let from = self.build_from(project_dir, boot).await?;
        let fingerprint =
            fingerprint_at(project_dir, &from.commit, &base.fingerprint, &command).await?;
        let current = self.record(project_id).await;
        if !force && self.usable(current.as_ref(), &fingerprint, boot).await? {
            if let Some(record) = current {
                boot.fact(
                    "snapshot",
                    format!("{} v{} (cached)", record.name, record.version),
                );
                return Ok(record);
            }
        }
        let wanted = Wanted {
            project_id: project_id.to_string(),
            project_dir: project_dir.to_path_buf(),
            base,
            command,
            default: build_command.is_none(),
            fingerprint,
            from,
        };
        if let Some(last) = current.as_ref().filter(|_| !force) {
            if self.fit_to_start_from(last, &wanted, boot).await? {
                return Ok(self.start_from_last(last.clone(), wanted, boot));
            }
        }
        self.build_now(wanted, current.as_ref(), force, boot).await
    }

    /// Build `wanted` on the base while the start waits, `current` being
    /// the project's snapshot it replaces. Remembers and returns it.
    async fn build_now(
        &self,
        wanted: Wanted,
        current: Option<&SnapshotRecord>,
        force: bool,
        boot: &BootReporter,
    ) -> CloudResult<SnapshotRecord> {
        let Wanted {
            project_id,
            fingerprint,
            from,
            ..
        } = &wanted;
        self.refuse_failed_again(project_id, fingerprint, &from.commit, force)?;
        boot.fact(
            "snapshot",
            format!(
                "{}: building ({})",
                names::project_snapshot(project_id),
                rebuild_reason(current, fingerprint, force)
            ),
        );
        boot.fact("build command", wanted.command.clone());
        let crates = current.and_then(|record| record.crates);
        let source = self.project_source(&wanted, crates, boot).await?;
        let outcome = self.build_project_retried(project_id, source, boot).await;
        self.remember_build(project_id, (fingerprint, &from.commit), &outcome);
        let record = outcome?;
        self.store(project_id, record.clone()).await?;
        Ok(record)
    }

    /// The steps that put `local` on the base builder and check it starts
    /// there; none when the base packages install aura. Refused before
    /// any machine is made when the last base build refused the same
    /// file, it needs a newer glibc than the machines have, or it says
    /// here it speaks an older node protocol than the hub.
    async fn binary_steps(
        &self,
        local: Option<LocalBinary>,
        boot: &BootReporter,
    ) -> CloudResult<Vec<Step>> {
        let Some(local) = local else {
            return Ok(Vec::new());
        };
        self.refuse_binary_again(&local, boot)?;
        local.ensure_loads_on_machines(&self.home)?;
        local.ensure_speaks_protocol(&self.home).await?;
        Ok(vec![
            Step::Upload {
                path: "/tmp/aura".into(),
                bytes: local.bytes,
            },
            Step::Run {
                command: "sudo install -m 0755 /tmp/aura /usr/local/bin/aura && rm -f /tmp/aura"
                    .into(),
                timeout: SHORT_STEP_TIMEOUT,
            },
            Step::CheckBinary { source: local.path },
        ])
    }
}

/// What of aura the base snapshot's fingerprint holds: its version and
/// the node protocol it speaks, not which build it is.
pub(super) fn base_key(aura_version: &str, protocol: u32) -> String {
    format!("{aura_version}+protocol{protocol}")
}

/// Hold `gate`, the one of `snapshot`, saying on `boot` when another
/// start is building it: this one then reuses what it built.
async fn wait_for<'a>(
    gate: &'a tokio::sync::Mutex<()>,
    snapshot: &str,
    boot: &BootReporter,
) -> tokio::sync::MutexGuard<'a, ()> {
    if let Ok(held) = gate.try_lock() {
        return held;
    }
    boot.fact(
        "snapshot",
        format!("{snapshot}: another agent's start is building it; waiting to reuse it"),
    );
    gate.lock().await
}

/// Why a snapshot is built now rather than reused.
fn rebuild_reason(
    current: Option<&SnapshotRecord>,
    fingerprint: &str,
    force: bool,
) -> &'static str {
    match current {
        _ if force => "rebuild asked for",
        None => "first build",
        Some(record) if record.fingerprint != fingerprint => {
            "toolchain, lockfiles or build changed"
        }
        Some(_) => "no longer on boxd",
    }
}
