//! Building a project's snapshot: its history at the build commit cloned
//! on a builder made from the base, then its build. A build on the
//! project's last snapshot instead moves that one's workspace to the
//! commit, so cargo rebuilds only what changed (a warm build), as does a
//! build on the base resumed on the builder a closed hub left
//! (`resume.rs`).

use std::path::{Path, PathBuf};

use aura_core_protocol::cloud::SnapshotOrigin;
use aura_core_types::time::now_ms;

use super::build::{Build, Step};
use super::build_watch::BuildWatch;
use super::thin::{thin_history, Full};
use super::why::KeyParts;
use super::{SnapshotBuilder, SnapshotRecord, SHORT_STEP_TIMEOUT, STEP_TIMEOUT};
use crate::boot::{human_bytes, BootReporter, BootStage};
use crate::delta::{self, BuildSource, HistoryBundle};
use crate::error::{CloudError, CloudResult};
use crate::exec_errors::is_transient;
use crate::names;
use crate::provider::{MachineInfo, MachineOrigin};

/// Warm builds in a row before one is made on the base again: each keeps
/// all the build output of the one before, what is outdated too.
pub(super) const MAX_WARM_BUILDS: u32 = 10;

/// The project snapshot a start wants: `project_dir` at `from`, built
/// with `command` on `base`, for `fingerprint`.
#[derive(Debug, Clone)]
pub(super) struct Wanted {
    pub(super) project_id: String,
    pub(super) project_dir: PathBuf,
    pub(super) base: SnapshotRecord,
    pub(super) command: String,
    /// Whether `command` is the project's default build.
    pub(super) default: bool,
    pub(super) fingerprint: String,
    /// What `fingerprint` was made of, kept on the record to say what
    /// changed when the next start rebuilds it.
    pub(super) parts: KeyParts,
    pub(super) from: BuildSource,
}

/// What a project snapshot is built from.
#[derive(Clone)]
pub(super) struct ProjectSource {
    /// The base snapshot a cold build's builder is made from.
    base: SnapshotRecord,
    /// The fingerprint it is built for, and what it was made of.
    fingerprint: String,
    parts: KeyParts,
    /// Where to get the pinned history if the builder can't fetch it.
    dir: PathBuf,
    from: BuildSource,
    origin: Option<String>,
    /// The build run on it, and what follows its output.
    command: String,
    watch: BuildWatch,
    /// About how many crates a build on the base compiles.
    crates: Option<u64>,
    /// Whether `command` only fetches: a light snapshot (`light.rs`).
    light: bool,
}

impl ProjectSource {
    /// This source as a light build: `fetch` instead of its command.
    pub(super) fn light(self, fetch: String) -> Self {
        Self {
            watch: BuildWatch::new(Path::new(""), &fetch, false),
            command: fetch,
            light: true,
            ..self
        }
    }
}

/// The builder only needs the hub's bundles if it can't get the pin itself.
pub(super) struct History {
    project: String,
    dir: PathBuf,
    from: BuildSource,
    origin: Option<String>,
    on: Destination,
}

enum Destination {
    Cold,
    Warm(Option<String>),
    Resumed,
}

/// What a project build's builder is made from.
#[derive(Clone, Copy)]
enum BuildOn<'a> {
    /// The base: everything is built.
    Base,
    /// The project's last snapshot: its build output is kept.
    Last(&'a SnapshotRecord),
    /// The builder a closed hub left mid-way through a build on the base:
    /// what that build had compiled is kept.
    Left(&'a MachineInfo),
}

impl BuildOn<'_> {
    fn start(self, base: String) -> (MachineOrigin, Destination) {
        match self {
            Self::Base => (MachineOrigin::Snapshot(base), Destination::Cold),
            Self::Last(last) => (
                MachineOrigin::Snapshot(last.name.clone()),
                Destination::Warm(last.commit.clone()),
            ),
            Self::Left(_) => (MachineOrigin::Snapshot(base), Destination::Resumed),
        }
    }

    /// `watch` of a build on a builder from this, expecting `crates` when
    /// it compiles everything, and the builder it resumes, if any. A warm
    /// or resumed build compiles what is left, nothing like a full build;
    /// one on a light snapshot compiles it all.
    fn watched(self, watch: BuildWatch, crates: Option<u64>) -> (BuildWatch, Option<MachineInfo>) {
        match self {
            Self::Base => (watch.expecting(crates), None),
            Self::Last(last) if last.light => (watch.expecting(crates), None),
            Self::Last(_) => (watch, None),
            Self::Left(left) => (watch, Some(left.clone())),
        }
    }

    /// The new record's aura build, warm builds in a row and crate
    /// estimate, after a build that compiled `compiled` crates on a
    /// builder from this; `base_build` is the base's aura build and
    /// `expected` the estimate before.
    fn carried(
        self,
        base_build: Option<String>,
        compiled: u64,
        expected: Option<u64>,
    ) -> (Option<String>, u32, Option<u64>) {
        match self {
            // A project snapshot is built on its base: its aura.
            Self::Base => (base_build, 0, Some(compiled).filter(|n| *n > 0)),
            // A light snapshot compiled nothing: this build compiled it
            // all, about what the next build on the base does.
            Self::Last(last) if last.light => (
                last.aura_build.clone(),
                last.warm + 1,
                Some(compiled).filter(|n| *n > 0).or(last.crates),
            ),
            Self::Last(last) => (last.aura_build.clone(), last.warm + 1, last.crates),
            // It compiled only what the closed hub's build hadn't.
            Self::Left(_) => (base_build, 0, expected),
        }
    }
}

impl SnapshotBuilder {
    /// Resolve only the URL here. The builder may not need a bundle at all.
    pub(super) async fn project_source(
        &self,
        wanted: &Wanted,
        crates: Option<u64>,
    ) -> CloudResult<ProjectSource> {
        let origin = if wanted.from.upstream.is_some() && !wanted.from.start {
            let dir = wanted.project_dir.clone();
            tokio::task::spawn_blocking(move || delta::origin_url(&dir))
                .await
                .map_err(|err| CloudError::io("read project origin", std::io::Error::other(err)))?
        } else {
            None
        };
        Ok(ProjectSource {
            base: wanted.base.clone(),
            fingerprint: wanted.fingerprint.clone(),
            parts: wanted.parts.clone(),
            dir: wanted.project_dir.clone(),
            from: wanted.from.clone(),
            origin,
            command: wanted.command.clone(),
            watch: BuildWatch::new(&wanted.project_dir, &wanted.command, wanted.default),
            crates,
            light: false,
        })
    }

    /// [`Self::build_project_retried`] on `last`, the project's last
    /// snapshot, keeping its build output; on the base when that build
    /// fails or `last` was built on [`MAX_WARM_BUILDS`] times in a row.
    pub(super) async fn build_project_on(
        &self,
        project_id: &str,
        source: ProjectSource,
        last: &SnapshotRecord,
        boot: &BootReporter,
    ) -> CloudResult<SnapshotRecord> {
        if last.warm < MAX_WARM_BUILDS {
            let on = BuildOn::Last(last);
            match self
                .build_project(project_id, source.clone(), on, boot)
                .await
            {
                Ok(record) => return Ok(record),
                Err(err) => {
                    tracing::warn!(project = project_id, error = %err, "a build on the last snapshot failed; building on the base");
                    boot.fact(
                        "snapshot",
                        format!(
                            "the build on {} failed, building on the base: {err}",
                            last.name
                        ),
                    );
                }
            }
        }
        self.build_project_retried(project_id, source, boot).await
    }

    /// Build the project's snapshot on the base, once more on a fresh
    /// builder when the first build failed for the machine's sake, not
    /// the code's ([`is_transient`]): killed for memory, out of disk, a
    /// download. A builder a closed hub left mid-build is built on first;
    /// when that fails, a new one is made.
    pub(super) async fn build_project_retried(
        &self,
        project_id: &str,
        source: ProjectSource,
        boot: &BootReporter,
    ) -> CloudResult<SnapshotRecord> {
        if let Some(left) = self.left_behind(project_id, &source.base).await {
            let on = BuildOn::Left(&left.machine);
            match self
                .build_project(project_id, source.clone(), on, boot)
                .await
            {
                Ok(record) => return Ok(record),
                Err(err) => {
                    tracing::warn!(project = project_id, builder = %left.machine.name, error = %err, "a build resumed where a closed hub left it failed; building on a new builder");
                    boot.fact(
                        "snapshot",
                        format!(
                            "resuming the build left on {} failed, building on a new builder: {err}",
                            left.machine.name
                        ),
                    );
                }
            }
        }
        let again = source.clone();
        match self
            .build_project(project_id, source, BuildOn::Base, boot)
            .await
        {
            Err(err) if is_transient(&err) => {
                tracing::warn!(project = project_id, error = %err, "snapshot build failed for the machine; trying once more");
                boot.fact(
                    "snapshot",
                    format!("the build failed for its machine, trying once more: {err}"),
                );
                self.build_project(project_id, again, BuildOn::Base, boot)
                    .await
            }
            outcome => outcome,
        }
    }

    /// Build `project_id`'s snapshot from `source` on a builder made from
    /// what `on` says. Returns its record, not yet stored.
    async fn build_project(
        &self,
        project_id: &str,
        source: ProjectSource,
        on: BuildOn<'_>,
        boot: &BootReporter,
    ) -> CloudResult<SnapshotRecord> {
        let commit = source.from.commit.clone();
        let (origin, destination) = on.start(source.base.name);
        let history = History {
            project: project_id.to_string(),
            dir: source.dir,
            from: source.from,
            origin: source.origin,
            on: destination,
        };
        let (watch, resume) = on.watched(source.watch, source.crates);
        let name = names::project_snapshot(project_id);
        let manifest = SnapshotOrigin {
            name: name.clone(),
            fingerprint: source.fingerprint.clone(),
            commit: Some(commit.clone()),
            built_ms: now_ms(),
        };
        let ledger = names::project_ledger(project_id);
        let build = Build {
            snapshot: &name,
            origin,
            resume,
            packages: Vec::new(),
            steps: project_steps(history, &source.command, watch),
            manifest: &manifest,
            project: Some(project_id),
            ledger: &ledger,
        };
        let built = self.build(build, boot).await?;
        boot.fact("snapshot", format!("{name} v{} (built)", built.version));
        let (aura_build, warm, carried) =
            on.carried(source.base.aura_build, built.crates, source.crates);
        // A light build compiles nothing: keep the estimate it was given.
        let crates = if source.light { source.crates } else { carried };
        Ok(SnapshotRecord {
            name,
            fingerprint: source.fingerprint,
            commit: Some(commit),
            version: built.version,
            built_ms: manifest.built_ms,
            aura_build,
            warm,
            crates,
            parts: Some(source.parts),
            light: source.light,
        })
    }
}

/// Say in the log that `project_id`'s builder gets the whole `history`,
/// and why.
fn log_full_upload(project_id: &str, reason: Full, history: &HistoryBundle) {
    let bytes = history.bytes.len() as u64;
    let commit: String = history.commit.chars().take(12).collect();
    tracing::info!(
        project = project_id,
        reason = reason.as_str(),
        bytes,
        size = %human_bytes(bytes),
        %commit,
        "uploading the project's whole history to the snapshot builder"
    );
}

/// The project's history at `from` as a git bundle, made off the async
/// runtime and shown on `boot`.
async fn bundle_history(
    dir: &Path,
    from: &BuildSource,
    boot: &BootReporter,
) -> CloudResult<HistoryBundle> {
    let dir = dir.to_path_buf();
    let from = from.clone();
    let history = boot
        .wait(
            BootStage::Snapshot,
            "bundling the project's history",
            None,
            tokio::task::spawn_blocking(move || delta::bundle_source(&dir, &from)),
        )
        .await
        .map_err(|err| CloudError::io("bundle project", std::io::Error::other(err)))??;
    boot.fact(
        "history",
        format!(
            "{} at {}",
            human_bytes(history.bytes.len() as u64),
            history.commit.chars().take(12).collect::<String>()
        ),
    );
    Ok(history)
}

impl History {
    /// A ref can move while the builder starts. Check the bundle's actual
    /// advertisement, not another read of the ref before or after bundling.
    fn check_pin(&self, bytes: &[u8]) -> CloudResult<()> {
        if self.from.start {
            // bundle_start verifies the scratch commit itself.
            return Ok(());
        }
        let name = self.from.upstream.as_deref().unwrap_or("HEAD");
        let pin = format!("{} {name}", self.from.commit);
        if bytes
            .split(|byte| *byte == b'\n')
            .take_while(|line| !line.is_empty())
            .any(|line| line == pin.as_bytes())
        {
            return Ok(());
        }
        Err(CloudError::Repo {
            project: self.dir.clone(),
            message: format!(
                "{name} moved while bundling snapshot commit {}",
                self.from.commit
            ),
        })
    }

    async fn fallback(&self, boot: &BootReporter) -> CloudResult<(String, Option<Vec<u8>>)> {
        use crate::workspace::{clone_snapshot, update_snapshot, update_snapshot_in_place};

        let commit = &self.from.commit;
        let upstream = self.from.upstream.as_deref();
        let reason = match &self.on {
            Destination::Cold => Full::OnBase,
            Destination::Resumed => Full::Resumed,
            Destination::Warm(since) => {
                let since = since.as_deref();
                match thin_history(&self.dir, &self.from, since, boot)
                    .await
                    .and_then(|thin| thin.into_bundle(since))
                {
                    Ok(None) => return Ok((update_snapshot_in_place(commit, upstream)?, None)),
                    Ok(Some(bytes)) => {
                        self.check_pin(&bytes)?;
                        return Ok((update_snapshot(commit, upstream)?, Some(bytes)));
                    }
                    Err(reason) => reason,
                }
            }
        };
        let history = bundle_history(&self.dir, &self.from, boot).await?;
        self.check_pin(&history.bytes)?;
        log_full_upload(&self.project, reason, &history);
        let upstream = history.upstream.as_deref();
        let script = match self.on {
            Destination::Cold => clone_snapshot(commit, upstream)?,
            _ => update_snapshot(commit, upstream)?,
        };
        Ok((script, Some(history.bytes)))
    }
}

impl SnapshotBuilder {
    pub(super) async fn prepare_history(
        &self,
        builder: &str,
        history: History,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        use crate::workspace::{pinned, update_snapshot_in_place, SNAPSHOT_BUNDLE};

        let from = &history.from;
        let cold = matches!(history.on, Destination::Cold);
        let direct = history
            .origin
            .as_deref()
            .and_then(|url| pinned::fetch(url, &from.commit, cold));
        let fetched = match direct {
            Some(fetch) => match self
                .run_command(builder, (fetch, SHORT_STEP_TIMEOUT), None, boot)
                .await
            {
                Ok(_) => true,
                Err(err) => {
                    tracing::warn!(builder, error = %err, "direct snapshot fetch failed; using bundle fallback");
                    false
                }
            },
            None => false,
        };
        let script = if fetched {
            update_snapshot_in_place(&from.commit, from.upstream.as_deref())?
        } else {
            let (script, bundle) = history.fallback(boot).await?;
            if let Some(bytes) = bundle {
                self.upload_step(builder, SNAPSHOT_BUNDLE, bytes, boot)
                    .await?;
            }
            script
        };
        self.run_command(builder, (script, SHORT_STEP_TIMEOUT), None, boot)
            .await?;
        Ok(())
    }
}

fn project_steps(history: History, command: &str, watch: BuildWatch) -> Vec<Step> {
    vec![
        Step::History(history),
        Step::Build {
            command: format!("set -e; cd \"$AURA_WORKSPACE\"; {command}"),
            timeout: STEP_TIMEOUT,
            watch,
        },
    ]
}
