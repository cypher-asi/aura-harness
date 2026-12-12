//! Keeping the base and each project's snapshot current: reused while
//! the fingerprint holds and boxd still has it, built otherwise.
//!
//! # Invariant
//!
//! A snapshot has at most one build at a time, in a task of its own that
//! holds the snapshot's gate until the build ends; every start that needs
//! it waits on the gate, then reuses what was built. No start owns the
//! build: one that stops waiting (its time ran out, it was stopped) leaves
//! it running. Every start waiting on the gate is shown the build as it
//! runs, the one that began it included, with what it missed when it
//! comes late ([`super::feed`]); the task passes the build's events on,
//! so they outlive the start that began it.

use std::future::Future;
use std::path::Path;
use std::sync::Arc;

use aura_core_protocol::cloud::SnapshotOrigin;
use aura_core_types::time::now_ms;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::OwnedMutexGuard;
use tokio::task::{JoinError, JoinHandle};
use tracing::Instrument;

use super::binary::LocalBinary;
use super::build::{Build, Step};
use super::feed::{BuildFeed, Gate};
use super::fingerprint::base_key_of;
use super::project::Wanted;
use super::source::{default_command_at, key_at};
use super::why::{report_rebuild, Key, BASE_REBUILT_BECAUSE, FIRST_BUILD, REBUILT_BECAUSE};
use super::{base_packages, AuraBinary, SnapshotBuilder, SnapshotRecord, SHORT_STEP_TIMEOUT};
use crate::boot::{BootEvent, BootReporter};
use crate::error::{CloudError, CloudResult};
use crate::names::{self, BASE_SNAPSHOT};
use crate::provider::MachineOrigin;

impl SnapshotBuilder {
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
    pub async fn ensure_base(self: &Arc<Self>) -> CloudResult<SnapshotRecord> {
        self.ensure_base_reported(&BootReporter::none()).await
    }

    /// [`Self::ensure_base`], showing a build on `boot`. The binary is
    /// read only when the base is built: a cached base needs none.
    ///
    /// # Errors
    ///
    /// As [`Self::ensure_base`].
    pub async fn ensure_base_reported(
        self: &Arc<Self>,
        boot: &BootReporter,
    ) -> CloudResult<SnapshotRecord> {
        let building = wait_for(self.gate(BASE_SNAPSHOT), BASE_SNAPSHOT, boot).await;
        // Not the build itself: a new build reaches new machines before
        // their first claim (`ProvisionRequest::update_to`), so a base
        // isn't rebuilt (and every project snapshot after it) for each
        // aura change. A new node protocol does rebuild it: an older node
        // can't be claimed to be updated.
        let version = base_key(&self.aura_version, aura_core_protocol::cloud::NODE_PROTOCOL);
        let key = base_key_of(self.size, &version);
        let current = self.record(BASE_SNAPSHOT).await;
        let stale = self.stale_because(current.as_ref(), &key, boot).await?;
        if let (None, Some(record)) = (&stale, &current) {
            boot.fact(
                "base image",
                format!("{BASE_SNAPSHOT} v{} (cached)", record.version),
            );
            return Ok(record.clone());
        }
        let reason = stale.unwrap_or_else(|| FIRST_BUILD.into());
        let this = Arc::clone(self);
        detached(building, boot, move |boot| async move {
            this.build_base_now(key, &version, &reason, &boot).await
        })
        .await
    }

    /// Build the base for `key` (aura `version`) because of `reason`: the
    /// binary read and checked first, and whether the builder took it
    /// remembered.
    async fn build_base_now(
        &self,
        key: Key,
        version: &str,
        reason: &str,
        boot: &BootReporter,
    ) -> CloudResult<SnapshotRecord> {
        let local = self.local_binary().await?;
        let built_with = local.as_ref().map(|local| local.digest.clone());
        let outcome: CloudResult<SnapshotRecord> = async {
            let steps = self.binary_steps(local, boot).await?;
            boot.fact(
                "base image",
                format!("{BASE_SNAPSHOT}: building ({reason}, aura {version})"),
            );
            report_rebuild(boot, BASE_REBUILT_BECAUSE, BASE_SNAPSHOT, reason);
            self.build_base((key, built_with.clone()), steps, boot)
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

    /// Build the base snapshot for `key` from a fresh machine: its
    /// packages, then `steps`. Remembers and returns it.
    async fn build_base(
        &self,
        (Key { fingerprint, parts }, aura_build): (Key, Option<String>),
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
            parts: Some(parts),
            light: false,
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
    /// `boot`. When the project's last snapshot can still host a member,
    /// that one is returned while the next builds in the background
    /// (`reuse.rs`).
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
        let force = force.then(|| "a rebuild was asked for".to_string());
        self.ensure_project_with(project_id, project_dir, build_command, force, boot)
            .await
    }

    /// [`Self::ensure_project_reported`], rebuilt on the base whatever the
    /// last snapshot holds, because of `reason`, which the start shows.
    ///
    /// # Errors
    ///
    /// As [`Self::ensure_project_reported`].
    pub async fn rebuild_project_reported(
        self: &Arc<Self>,
        project_id: &str,
        project_dir: &Path,
        build_command: Option<&str>,
        reason: String,
        boot: &BootReporter,
    ) -> CloudResult<SnapshotRecord> {
        self.ensure_project_with(project_id, project_dir, build_command, Some(reason), boot)
            .await
    }

    /// The project's snapshot: reused when its key holds and boxd has it,
    /// else started from the last one or built, always rebuilt with the
    /// reason `force` gives.
    async fn ensure_project_with(
        self: &Arc<Self>,
        project_id: &str,
        project_dir: &Path,
        build_command: Option<&str>,
        force: Option<String>,
        boot: &BootReporter,
    ) -> CloudResult<SnapshotRecord> {
        let base = self.ensure_base_reported(boot).await?;
        let snapshot = names::project_snapshot(project_id);
        let building = wait_for(self.gate(project_id), &snapshot, boot).await;
        let from = self.build_from(project_dir, boot).await?;
        let command = match build_command {
            Some(command) => command.to_string(),
            None => default_command_at(project_dir, &from.commit).await?,
        };
        let key = key_at(project_dir, &from.commit, &base.fingerprint, &command).await?;
        let current = self.record(project_id).await;
        let stale = match &force {
            Some(reason) => Some(reason.clone()),
            None => self.stale_because(current.as_ref(), &key, boot).await?,
        };
        let wanted = Wanted {
            project_id: project_id.to_string(),
            project_dir: project_dir.to_path_buf(),
            base,
            command,
            default: build_command.is_none(),
            fingerprint: key.fingerprint,
            parts: key.parts,
            from,
        };
        if let (None, Some(record)) = (&stale, &current) {
            return Ok(self.reuse(record, wanted, boot));
        }
        let reason = stale.unwrap_or_else(|| FIRST_BUILD.into());
        if let Some(last) = current.as_ref().filter(|_| force.is_none()) {
            if let Some(next) = self.fit_to_start_from(last, &wanted, boot).await? {
                tracing::info!(%snapshot, %reason, ?next, "starting from the last snapshot while the next builds");
                return Ok(self.start_from_last(last.clone(), wanted, (next, &reason), boot));
            }
        }
        let this = Arc::clone(self);
        let forced = force.is_some();
        detached(building, boot, move |boot| async move {
            let current = current.as_ref();
            this.build_now(wanted, current, (&reason, forced), &boot)
                .await
        })
        .await
    }

    /// `record`, current for `wanted`, shown as cached; a light one's full
    /// build is started unless it runs (`light.rs`).
    fn reuse(
        self: &Arc<Self>,
        record: &SnapshotRecord,
        wanted: Wanted,
        boot: &BootReporter,
    ) -> SnapshotRecord {
        let light = if record.light { ", light" } else { "" };
        boot.fact(
            "snapshot",
            format!("{} v{} (cached{light})", record.name, record.version),
        );
        if record.light {
            self.finish_light(record, wanted, boot);
        }
        record.clone()
    }

    /// Build `wanted` on the base while the start waits, `current` being
    /// the project's snapshot it replaces, because of `reason` (`forced`
    /// when asked for, which tries a commit whose build failed again):
    /// a light snapshot when it may be one, its full build following in
    /// the background (`light.rs`). Remembers and returns it.
    async fn build_now(
        self: &Arc<Self>,
        wanted: Wanted,
        current: Option<&SnapshotRecord>,
        (reason, forced): (&str, bool),
        boot: &BootReporter,
    ) -> CloudResult<SnapshotRecord> {
        let Wanted {
            project_id,
            fingerprint,
            from,
            ..
        } = &wanted;
        self.refuse_failed_again(project_id, fingerprint, &from.commit, forced)?;
        let snapshot = names::project_snapshot(project_id);
        boot.fact("snapshot", format!("{snapshot}: building ({reason})"));
        report_rebuild(boot, REBUILT_BECAUSE, &snapshot, reason);
        boot.fact("build command", wanted.command.clone());
        let crates = current.and_then(|record| record.crates);
        let light = self.light_source(&wanted, crates, boot).await?;
        let is_light = light.is_some();
        let source = match light {
            Some(source) => {
                boot.fact(
                    "snapshot",
                    format!("{snapshot}: light first (cloned and fetched), the full build follows"),
                );
                source
            }
            None => self.project_source(&wanted, crates, boot).await?,
        };
        let outcome = self.build_project_retried(project_id, source, boot).await;
        self.remember_build(project_id, (fingerprint, &from.commit), &outcome);
        let record = outcome?;
        self.store(project_id, record.clone()).await?;
        if is_light {
            self.finish_light(&record, wanted, boot);
        }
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

/// A snapshot's gate, held, and the feed of its builds.
struct Held {
    lock: OwnedMutexGuard<()>,
    feed: BuildFeed,
    /// The snapshot's name, which its build's log lines carry
    snapshot: String,
}

/// Hold `gate`, the one of `snapshot`. While another start holds it,
/// this start says so on `boot` and is shown the build that start runs,
/// if any ([`BuildFeed::join`]): it then reuses what was built.
async fn wait_for(gate: Gate, snapshot: &str, boot: &BootReporter) -> Held {
    let Gate { lock, feed } = gate;
    let snapshot_name = snapshot.to_string();
    if let Ok(lock) = Arc::clone(&lock).try_lock_owned() {
        return Held {
            lock,
            feed,
            snapshot: snapshot_name,
        };
    }
    tracing::info!(snapshot, "a start waits on the snapshot's gate");
    boot.fact(
        "snapshot",
        format!("{snapshot}: in use by another start; waiting for it"),
    );
    let watching = feed.join(boot);
    let lock = lock.lock_owned().await;
    watching.waited();
    Held {
        lock,
        feed,
        snapshot: snapshot_name,
    }
}

/// What `build` returns, run with a reporter of its own in a task that
/// holds `gate` until it ends. What it shows goes to every start waiting
/// on the gate, and on `boot` while this start waits for it. Dropping
/// this future leaves the build running, shown to the starts still
/// waiting. The build logs in a span of its own, `snapshot_build`: no
/// one start's.
async fn detached<F>(
    gate: Held,
    boot: &BootReporter,
    build: impl FnOnce(BootReporter) -> F,
) -> CloudResult<SnapshotRecord>
where
    F: Future<Output = CloudResult<SnapshotRecord>> + Send + 'static,
{
    let _watching = gate.feed.begin(boot);
    let (shown, events) = BootReporter::channel();
    let span = tracing::info_span!("snapshot_build", snapshot = %gate.snapshot);
    let work = tokio::spawn(build(shown).instrument(span));
    tokio::spawn(relayed(gate, work, events))
        .await
        .map_err(build_lost)?
}

/// The outcome of the build `work`, its `events` passed on to the gate's
/// feed until it ends, from a task of their own so a step blocking its
/// thread doesn't hold them up. The feed ends before the gate is let go,
/// so a start waiting on whichever start holds the gate next isn't shown
/// a build that is over.
async fn relayed(
    gate: Held,
    mut work: JoinHandle<CloudResult<SnapshotRecord>>,
    mut events: UnboundedReceiver<BootEvent>,
) -> CloudResult<SnapshotRecord> {
    let ended = loop {
        tokio::select! {
            biased;
            Some(event) = events.recv() => gate.feed.send(&event),
            ended = &mut work => break ended,
        }
    };
    while let Ok(event) = events.try_recv() {
        gate.feed.send(&event);
    }
    gate.feed.end();
    drop(gate.lock);
    ended.map_err(build_lost)?
}

/// A snapshot build's task that panicked or was cancelled, as an error.
fn build_lost(err: JoinError) -> CloudError {
    CloudError::io("build a snapshot", std::io::Error::other(err))
}
