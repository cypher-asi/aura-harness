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
use super::thin::{Full, Shipped, Thin};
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
    /// The project's history at the build commit.
    history: HistoryBundle,
    /// The build run on it, and what follows its output.
    command: String,
    watch: BuildWatch,
    /// About how many crates a build on the base compiles.
    crates: Option<u64>,
    /// Whether `command` only fetches: a light snapshot (`light.rs`).
    light: bool,
    /// The commits a build on the last snapshot needs, when bundled
    /// (`thin.rs`); a build on it uploads `history` without, for the
    /// reason given.
    thin: Result<Thin, Full>,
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

    /// This source with `thin`, for a build on the last snapshot.
    pub(super) fn with_thin(self, thin: Result<Thin, Full>) -> Self {
        Self { thin, ..self }
    }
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
    /// The builder's origin, the script that puts `history` in its
    /// workspace and what it uploads for it, `base` being the base
    /// snapshot. A build on the last snapshot ships only `thin`'s
    /// commits when it has them; every other build ships the whole
    /// history, saying why.
    fn start(
        self,
        base: String,
        history: &HistoryBundle,
        thin: &Result<Thin, Full>,
    ) -> CloudResult<(MachineOrigin, String, Shipped)> {
        let (commit, upstream) = (history.commit.as_str(), history.upstream.as_deref());
        Ok(match self {
            Self::Base => (
                MachineOrigin::Snapshot(base),
                crate::workspace::clone_snapshot(commit, upstream)?,
                Shipped::Full(Full::OnBase),
            ),
            Self::Last(last) => {
                let origin = MachineOrigin::Snapshot(last.name.clone());
                let thin = match thin {
                    Ok(thin) => thin.update(last.commit.as_deref(), history)?,
                    Err(reason) => Err(*reason),
                };
                match thin {
                    Ok((script, shipped)) => (origin, script, shipped),
                    Err(reason) => (
                        origin,
                        crate::workspace::update_snapshot(commit, upstream)?,
                        Shipped::Full(reason),
                    ),
                }
            }
            Self::Left(_) => (
                MachineOrigin::Snapshot(base),
                crate::workspace::update_snapshot(commit, upstream)?,
                Shipped::Full(Full::Resumed),
            ),
        })
    }

    /// [`Self::start`] for `project_id`'s build, with the bundle uploaded
    /// (`None` for none). A whole-history upload is logged with its
    /// reason and size, so a large upload can be traced afterwards.
    fn ship(
        self,
        project_id: &str,
        base: String,
        history: HistoryBundle,
        thin: &Result<Thin, Full>,
    ) -> CloudResult<(MachineOrigin, String, Option<Vec<u8>>)> {
        let (origin, script, shipped) = self.start(base, &history, thin)?;
        if let Shipped::Full(reason) = &shipped {
            log_full_upload(project_id, *reason, &history);
        }
        Ok((origin, script, shipped.bytes(history.bytes)))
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
    /// The source of `wanted`'s build: its history bundled, shown on
    /// `boot`. A build on the base is expected to compile about `crates`.
    pub(super) async fn project_source(
        &self,
        wanted: &Wanted,
        crates: Option<u64>,
        boot: &BootReporter,
    ) -> CloudResult<ProjectSource> {
        let history = bundle_history(&wanted.project_dir, &wanted.from, boot).await?;
        Ok(ProjectSource {
            base: wanted.base.clone(),
            fingerprint: wanted.fingerprint.clone(),
            parts: wanted.parts.clone(),
            history,
            command: wanted.command.clone(),
            watch: BuildWatch::new(&wanted.project_dir, &wanted.command, wanted.default),
            crates,
            light: false,
            thin: Err(Full::NotBundled),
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
        let ProjectSource {
            base,
            fingerprint,
            parts,
            history,
            command,
            watch,
            crates,
            light,
            thin,
        } = source;
        let commit = history.commit.clone();
        let (origin, script, bundle) = on.ship(project_id, base.name, history, &thin)?;
        let (watch, resume) = on.watched(watch, crates);
        let name = names::project_snapshot(project_id);
        let manifest = SnapshotOrigin {
            name: name.clone(),
            fingerprint: fingerprint.clone(),
            commit: Some(commit.clone()),
            built_ms: now_ms(),
        };
        let ledger = names::project_ledger(project_id);
        let build = Build {
            snapshot: &name,
            origin,
            resume,
            packages: Vec::new(),
            steps: project_steps(bundle, script, &command, watch),
            manifest: &manifest,
            project: Some(project_id),
            ledger: &ledger,
        };
        let built = self.build(build, boot).await?;
        boot.fact("snapshot", format!("{name} v{} (built)", built.version));
        let (aura_build, warm, carried) = on.carried(base.aura_build, built.crates, crates);
        // A light build compiles nothing: keep the estimate it was given.
        let crates = if light { crates } else { carried };
        Ok(SnapshotRecord {
            name,
            fingerprint,
            commit: Some(commit),
            version: built.version,
            built_ms: manifest.built_ms,
            aura_build,
            warm,
            crates,
            parts: Some(parts),
            light,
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

/// The steps of a project build: the history `bundle` uploaded (when
/// there is one) and put in the workspace by `script`, then `command`
/// there, `watch`ed.
fn project_steps(
    bundle: Option<Vec<u8>>,
    script: String,
    command: &str,
    watch: BuildWatch,
) -> Vec<Step> {
    let upload = bundle.map(|bytes| Step::Upload {
        path: crate::workspace::SNAPSHOT_BUNDLE.into(),
        bytes,
    });
    let rest = [
        Step::Run {
            command: script,
            timeout: SHORT_STEP_TIMEOUT,
        },
        Step::Build {
            command: format!("set -e; cd \"$AURA_WORKSPACE\"; {command}"),
            timeout: STEP_TIMEOUT,
            watch,
        },
    ];
    upload.into_iter().chain(rest).collect()
}
