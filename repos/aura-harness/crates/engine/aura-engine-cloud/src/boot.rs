//! What a machine coming up shows while it happens: the stages of a
//! move to the cloud, a move back or a wake, the facts boxd reports
//! about the machine, and the output of the commands run on it. The app
//! draws these as a boot console in the agent's chat. A stage blocked on
//! a slow call says what it waits on and for how long at most, so a slow
//! boot can be told from a stuck one.
//!
//! ## Invariants
//!
//! - Nothing secret is reported: facts are built from machine info and
//!   names only, and the output of the node claim (whose input carries
//!   tokens) is never streamed.
//! - Reporting never blocks or fails the work it reports on: the channel
//!   is unbounded and a closed receiver is ignored.
//! - A waiting line is cleared when its wait ends, however it ends
//!   (done, failed or dropped).
//! - What a reporter is told is logged at info where it happens (stages,
//!   waits with what they waited on and for how long, facts, plans), so
//!   the span it runs in names the boot (`docs/boot-logs.md`); progress
//!   and command output are only shown.

use std::fmt::Display;
use std::future::Future;
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

/// Longest log line kept, in characters.
pub const MAX_LINE_CHARS: usize = 400;

/// A step of bringing an agent's machine up or an agent back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BootStage {
    /// Reach boxd and take back the machines placed agents had.
    Connect,
    /// Hand the owner's plan secrets to boxd.
    Plans,
    /// Hand the project's GitHub token to boxd.
    Repo,
    /// Find or build the project snapshot.
    Snapshot,
    /// Check the org has room for another machine.
    Quota,
    /// Create the machine.
    Create,
    /// Set its bot protection and hibernation backstop.
    Configure,
    /// Give its node the hub's tokens.
    Claim,
    /// Run a disposable model turn on an already claimed managed node.
    Readiness,
    /// Bring the project files up to date on it.
    SyncFiles,
    /// Give its node the agent's record.
    ImportRecord,
    /// Run the first command in a launched machine's workspace
    /// (`docs/cloud-boot/phases.md`, probe).
    Probe,
    /// Wake a sleeping machine.
    Wake,
    /// Stop the agent writing on its node.
    Seal,
    /// Copy what the node wrote back here.
    CopyRecord,
    /// Apply the machine's changes to the project folder.
    PullChanges,
    /// Destroy the machine.
    Destroy,
    /// See whether the node runs the hub's aura build, and may be
    /// updated now.
    CheckVersion,
    /// Send the hub's cloud build to the machine.
    UploadBuild,
    /// Check the new build starts on the machine.
    CheckBuild,
    /// Put the new build in place.
    InstallBuild,
    /// Restart the node on the new build.
    RestartNode,
    /// Give the restarted node the hub's tokens again.
    Reclaim,
    /// Attach to the turn its machine runs, or collect the reply of one
    /// that ended meanwhile.
    Reattach,
    /// Make, finish or check the user's cloud hub (`hub_host::activate`),
    /// when a coordinator's switch is flipped to the cloud.
    CloudHub,
}

impl BootStage {
    /// Stable key, for matching updates to a stage.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Connect => "connect",
            Self::Plans => "plans",
            Self::Repo => "repo",
            Self::Snapshot => "snapshot",
            Self::Quota => "quota",
            Self::Create => "create",
            Self::Configure => "configure",
            Self::Claim => "claim",
            Self::Readiness => "readiness",
            Self::SyncFiles => "sync_files",
            Self::ImportRecord => "import_record",
            Self::Probe => "probe",
            Self::Wake => "wake",
            Self::Seal => "seal",
            Self::CopyRecord => "copy_record",
            Self::PullChanges => "pull_changes",
            Self::Destroy => "destroy",
            Self::CheckVersion => "check_version",
            Self::UploadBuild => "upload_build",
            Self::CheckBuild => "check_build",
            Self::InstallBuild => "install_build",
            Self::RestartNode => "restart_node",
            Self::Reclaim => "reclaim",
            Self::Reattach => "reattach",
            Self::CloudHub => "cloud_hub",
        }
    }

    /// What the stage does, for the checklist.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Connect => "Connecting to boxd",
            Self::Plans => "Selecting model access",
            Self::Repo => "Sharing GitHub access",
            Self::Snapshot => "Preparing project snapshot",
            Self::Quota => "Checking machine quota",
            Self::Create => "Creating machine",
            Self::Configure => "Configuring machine",
            Self::Claim => "Claiming aura node",
            Self::Readiness => "Checking VM readiness",
            Self::SyncFiles => "Syncing project files",
            Self::ImportRecord => "Importing agent record",
            Self::Probe => "Checking the agent's workspace",
            Self::Wake => "Waking machine",
            Self::Seal => "Sealing agent on its node",
            Self::CopyRecord => "Copying record back",
            Self::PullChanges => "Pulling changes",
            Self::Destroy => "Destroying machine",
            Self::CheckVersion => "Checking its aura version",
            Self::UploadBuild => "Uploading build",
            Self::CheckBuild => "Checking the build starts",
            Self::InstallBuild => "Installing build",
            Self::RestartNode => "Restarting node",
            Self::Reclaim => "Claiming node again",
            Self::Reattach => "Reattaching to its turn",
            Self::CloudHub => "Making your cloud hub",
        }
    }
}

/// Where a stage is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StageState {
    /// Under way.
    Started,
    /// Finished after `ms`.
    Done {
        /// Milliseconds it took.
        ms: u64,
    },
    /// Not needed, and why.
    Skipped(String),
    /// Failed, and why.
    Failed(String),
}

/// One thing to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BootEvent {
    /// The stages a move runs, in order, before the first starts. Stages
    /// that turn out to be needed besides go in before those not begun.
    Plan(Vec<BootStage>),
    /// A stage changed.
    Stage {
        /// The stage.
        stage: BootStage,
        /// Its new state.
        state: StageState,
    },
    /// Something known about the machine or the move; a later fact with
    /// the same key replaces it.
    Fact {
        /// What it is (`region`, `machine`, ...).
        key: String,
        /// Its value.
        value: String,
    },
    /// A line a command printed.
    Log {
        /// The stage the command runs in.
        stage: BootStage,
        /// Whether it came on stderr.
        stderr: bool,
        /// The line, without escapes.
        line: String,
    },
    /// How far a stage has got.
    Progress {
        /// The stage.
        stage: BootStage,
        /// Done so far.
        done: u64,
        /// Out of.
        total: u64,
    },
    /// What a running stage is waiting on now, and how long it may take;
    /// `what: None` clears it. A wait replaced without being cleared
    /// first is the same wait going on, so keeps its clock.
    Waiting {
        /// The stage.
        stage: BootStage,
        /// The call or command pending, e.g. `boxd is creating aura-x
        /// from snapshot y`.
        what: Option<String>,
        /// When it gives up, if it does.
        limit: Option<Duration>,
    },
}

/// Where boot events go. Cheap to clone; [`Self::none`] drops them.
#[derive(Debug, Clone, Default)]
pub struct BootReporter {
    tx: Option<mpsc::UnboundedSender<BootEvent>>,
}

impl BootReporter {
    /// A reporter that shows nothing.
    #[must_use]
    pub const fn none() -> Self {
        Self { tx: None }
    }

    /// A reporter and the events it sends.
    #[must_use]
    pub fn channel() -> (Self, mpsc::UnboundedReceiver<BootEvent>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (Self { tx: Some(tx) }, rx)
    }

    /// Whether anyone listens.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.tx.as_ref().is_some_and(|tx| !tx.is_closed())
    }

    /// Send `event`.
    pub fn send(&self, event: BootEvent) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(event);
        }
    }

    /// Report the stages to come.
    pub fn plan(&self, stages: &[BootStage]) {
        let keys: Vec<&str> = stages.iter().map(|stage| stage.key()).collect();
        tracing::info!(stages = keys.join(","), "boot plan");
        self.send(BootEvent::Plan(stages.to_vec()));
    }

    /// Report a fact.
    pub fn fact(&self, key: impl Into<String>, value: impl Into<String>) {
        let (key, value) = (key.into(), value.into());
        tracing::info!(key = key.as_str(), value = value.as_str(), "boot fact");
        self.send(BootEvent::Fact { key, value });
    }

    /// Report `stage` as not needed.
    pub fn skip(&self, stage: BootStage, reason: impl Into<String>) {
        let reason = reason.into();
        tracing::info!(
            stage = stage.key(),
            reason = reason.as_str(),
            "boot stage skipped"
        );
        self.send(BootEvent::Stage {
            stage,
            state: StageState::Skipped(reason),
        });
    }

    /// Report `stage` as begun, for one whose end comes some other way
    /// than [`Self::run`] (a stream that attaches later).
    pub fn begin(&self, stage: BootStage) {
        tracing::info!(stage = stage.key(), "boot stage started");
        self.send(BootEvent::Stage {
            stage,
            state: StageState::Started,
        });
    }

    /// Report `stage` as done after `ms`.
    pub fn finish(&self, stage: BootStage, ms: u64) {
        tracing::info!(stage = stage.key(), ms, "boot stage done");
        self.send(BootEvent::Stage {
            stage,
            state: StageState::Done { ms },
        });
    }

    /// Report how far `stage` has got.
    pub fn progress(&self, stage: BootStage, done: u64, total: u64) {
        self.send(BootEvent::Progress { stage, done, total });
    }

    /// Report a line of command output.
    pub fn log(&self, stage: BootStage, stderr: bool, line: impl Into<String>) {
        self.send(BootEvent::Log {
            stage,
            stderr,
            line: line.into(),
        });
    }

    /// Say `stage` waits on `what` now, giving up after `limit`.
    pub fn waiting(&self, stage: BootStage, what: impl Into<String>, limit: Option<Duration>) {
        self.send(BootEvent::Waiting {
            stage,
            what: Some(what.into()),
            limit,
        });
    }

    /// Say `stage` waits on nothing now.
    pub fn done_waiting(&self, stage: BootStage) {
        self.send(BootEvent::Waiting {
            stage,
            what: None,
            limit: None,
        });
    }

    /// Await `work`, showing on `stage` that it waits on `what` (giving
    /// up after `limit`) until it ends, however it ends: the line is
    /// cleared when `work` finishes, and when the wait is dropped.
    pub async fn wait<T>(
        &self,
        stage: BootStage,
        what: impl Into<String>,
        limit: Option<Duration>,
        work: impl Future<Output = T>,
    ) -> T {
        let what = what.into();
        let limit_ms = limit.map(ms_of);
        tracing::info!(
            stage = stage.key(),
            what = what.as_str(),
            limit_ms,
            "boot waits"
        );
        self.waiting(stage, what.clone(), limit);
        let _clear = ClearWait {
            reporter: self,
            stage,
            what,
            started: Instant::now(),
        };
        work.await
    }

    /// Run `work` as `stage`: started now, then done or failed with its
    /// error.
    ///
    /// # Errors
    ///
    /// `work`'s error, unchanged.
    pub async fn run<T, E: Display>(
        &self,
        stage: BootStage,
        work: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        self.send(BootEvent::Stage {
            stage,
            state: StageState::Started,
        });
        tracing::info!(stage = stage.key(), "boot stage started");
        let started = Instant::now();
        let mut guard = RunningStage {
            reporter: Some(self),
            stage,
            started,
        };
        let result = work.await;
        guard.reporter = None;
        let ms = ms_of(started.elapsed());
        let state = match &result {
            Ok(_) => {
                tracing::info!(stage = stage.key(), ms, "boot stage done");
                StageState::Done { ms }
            }
            Err(err) => {
                tracing::warn!(stage = stage.key(), ms, error = %err, "boot stage failed");
                StageState::Failed(err.to_string())
            }
        };
        self.send(BootEvent::Stage { stage, state });
        result
    }

    /// Command output of `stage`, fed chunk by chunk, reported line by
    /// line.
    #[must_use]
    pub fn output(&self, stage: BootStage) -> OutputLines {
        OutputLines {
            reporter: self.clone(),
            stage,
            stdout: LineSplitter::default(),
            stderr: LineSplitter::default(),
        }
    }
}

// A dropped future has no result to report. End the row without guessing
// whether this was an explicit cancellation or the outer start deadline.
struct RunningStage<'a> {
    reporter: Option<&'a BootReporter>,
    stage: BootStage,
    started: Instant,
}

impl Drop for RunningStage<'_> {
    fn drop(&mut self) {
        if let Some(reporter) = self.reporter {
            tracing::info!(
                stage = self.stage.key(),
                ms = ms_of(self.started.elapsed()),
                "boot stage interrupted"
            );
            reporter.send(BootEvent::Stage {
                stage: self.stage,
                state: StageState::Failed("Interrupted before completion".into()),
            });
        }
    }
}

/// Clears a waiting line when dropped: when its wait ends or is dropped.
struct ClearWait<'a> {
    reporter: &'a BootReporter,
    stage: BootStage,
    what: String,
    started: Instant,
}

impl Drop for ClearWait<'_> {
    fn drop(&mut self) {
        let ms = ms_of(self.started.elapsed());
        let what = self.what.as_str();
        tracing::info!(stage = self.stage.key(), what, ms, "boot wait ended");
        self.reporter.done_waiting(self.stage);
    }
}

/// `duration` in whole milliseconds.
fn ms_of(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

mod output;
pub use output::{clean_line, human_bytes, LineSplitter, OutputLines};

#[cfg(test)]
mod tests;
