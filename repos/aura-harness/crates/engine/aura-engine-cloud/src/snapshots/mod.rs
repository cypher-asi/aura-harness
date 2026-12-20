//! Snapshots that make cloud agents start warm.
//!
//! boxd snapshots capture memory and disk, so a machine restored from
//! one resumes with whatever the builder was running: the toolchain
//! installed, the project built, and the aura node already listening
//! (unclaimed, until the hub claims it).
//!
//! | Snapshot | Built from | Holds |
//! |---|---|---|
//! | [`BASE_SNAPSHOT`](names::BASE_SNAPSHOT) | a fresh machine | build tools, rustup, the aura binary |
//! | `aura-proj-<project>` | the base | the project at a commit, fetched and built |
//!
//! A snapshot is rebuilt when its fingerprint changes: the bootstrap
//! script, the aura version, the machine size, the toolchain file, the
//! lockfiles or the build command. boxd keeps only the latest version of
//! a name, so one name per project is enough.
//!
//! A start never waits for a full precompile
//! (`docs/cloud-snapshot-builds.md` has the choices and the numbers):
//!
//! - When the project's last snapshot can still host a member (built on
//!   the current base, at a commit this checkout has, ready on boxd), the
//!   start uses it whatever changed since, and the next snapshot builds in
//!   the background (`reuse.rs`): on the last one, keeping its build
//!   output and uploading only the new commits (`thin.rs`), while the
//!   toolchain files hold; on the base otherwise. A build on the last
//!   snapshot that fails is made again on the base, as is the one after
//!   ten in a row.
//! - When none can (a first build, a new base, a snapshot boxd lost), the
//!   start waits only for a light snapshot, the project cloned and its
//!   crates fetched, and the full build follows in the background on it
//!   (`light.rs`). Only the default Cargo build is split so.
//! - While a build runs, its progress (workspace, crates compiled,
//!   elapsed time, time since cargo last printed) goes to aura.log at
//!   least every minute (`build/progress.rs`).
//!
//! ## Failure modes
//!
//! A builder that fails is destroyed and the error recorded on the
//! project's ledger; the previous snapshot (if any) stays in use.
//! Builders also carry a delete-after of [`BUILDER_TTL_SECS`], so a hub
//! that dies mid-build leaves nothing running for long. Until then, the
//! project's next build on the base is made on the builder it left, so
//! cargo carries on from what that build had compiled (`resume.rs`).
//!
//! A base build that refuses the cloud build (too old a node protocol,
//! too new a glibc, or not starting on the image) is remembered: later
//! starts are refused at once, without a builder, until the file changes
//! (`refused.rs`), and the hub rebuilds it meanwhile when it has its
//! source tree (`cloud_build.rs`).

mod adopt;
mod binary;
mod build;
mod build_watch;
mod built_from;
mod cloud_build;
pub(crate) use cloud_build::source_script;
mod ensure;
mod feed;
mod fingerprint;
mod index;
mod light;
mod project;
mod refused;
mod resume;
mod reuse;
mod save;
mod source;
mod thin;
mod why;

pub use self::binary::{binary_digest, cloud_binary_path, CHECK_BINARY, CHECK_PROTOCOL};
pub use self::build::uploading;
pub use self::fingerprint::{
    base_fingerprint, default_build_command, default_build_command_at, project_fingerprint,
    project_fingerprint_at,
};
pub use self::index::{SnapshotIndex, SnapshotRecord};

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use aura_config::MachineSize;
use tokio::sync::Mutex;

use crate::error::CloudResult;
use crate::fleet::VmLedger;
use crate::names;
use crate::provider::VmProvider;

/// Bump when [`base_packages`] or the node start changes.
pub const BOOTSTRAP_VERSION: &str = "4";
/// Where a machine finds out which snapshot it came from.
pub const SNAPSHOT_MANIFEST: &str = "/etc/aura/snapshot.json";
/// Builders delete themselves after this long, seconds.
pub const BUILDER_TTL_SECS: u64 = 2 * 60 * 60;
/// Limit on one build step.
pub const STEP_TIMEOUT: Duration = Duration::from_secs(90 * 60);
/// Limit on short steps.
pub const SHORT_STEP_TIMEOUT: Duration = Duration::from_secs(120);
/// How long to wait for a saved snapshot to become ready.
pub const READY_WAIT: Duration = Duration::from_secs(10 * 60);

/// Stops a running node and waits for it to exit: a machine restored
/// from a snapshot comes back with the snapshot's node running, and a
/// new node can't open the store until the old one lets go of it. A
/// runner machine's node, a systemd service
/// ([`crate::queue_runner::boot`]), is stopped through systemd first, or
/// the kill below would count as a crash and systemd would start it
/// again. `-x` matches by process name; `-f` would match this shell too.
pub const STOP_NODE: &str = "if [ -f /etc/systemd/system/aura-node.service ]; then \
sudo systemctl stop aura-node.service || true; fi; \
pkill -x aura || true; \
for i in $(seq 1 30); do pgrep -x aura >/dev/null || break; sleep 1; done; \
pkill -9 -x aura || true; while pgrep -x aura >/dev/null; do sleep 1; done";

/// Starts the node unclaimed, in the background, with the machine env:
/// through systemd on a runner machine that has the node's unit
/// ([`crate::queue_runner::boot`]), else as a background process.
pub const START_NODE: &str = "set -e; sudo mkdir -p /var/log/aura; sudo chown \"$(id -u)\" /var/log/aura; \
set -a; . /etc/aura/machine.env; set +a; \
if [ -f /etc/systemd/system/aura-node.service ] && [ -d /run/systemd/system ]; then \
sudo systemctl start aura-node.service; \
else nohup aura run --ui none > /var/log/aura/node.log 2>&1 < /dev/null & fi; \
for i in $(seq 1 60); do curl -fsS \"http://127.0.0.1:${AURA_LISTEN_ADDR##*:}/health\" >/dev/null 2>&1 && exit 0; sleep 1; done; \
echo 'aura node did not come up' >&2; df -Ph / >&2 || true; tail -n 40 /var/log/aura/node.log >&2; exit 1";

/// Setup commands of the base builder, run in order as the machine's
/// user (with `sudo` where root is needed), so the toolchains land in
/// that user's home.
#[must_use]
pub fn base_packages() -> Vec<String> {
    vec![
        "sudo apt-get update -y".into(),
        "sudo DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
         build-essential clang mold cmake pkg-config libssl-dev libclang-dev git curl ca-certificates \
         python3 nodejs npm libdbus-1-3 libdbus-1-dev libssl3"
            .into(),
        "curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable \
         --component rustfmt --component clippy"
            .into(),
        "sudo ln -sf \"$HOME/.cargo/bin/\"* /usr/local/bin/ && cargo --version".into(),
        // GitHub's CLI, from GitHub's own apt repository, for pull requests.
        "sudo mkdir -p -m 755 /etc/apt/keyrings \
         && curl -fsSL https://cli.github.com/packages/githubcli-archive-keyring.gpg \
            | sudo tee /etc/apt/keyrings/githubcli-archive-keyring.gpg > /dev/null \
         && sudo chmod go+r /etc/apt/keyrings/githubcli-archive-keyring.gpg \
         && echo \"deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/githubcli-archive-keyring.gpg] \
            https://cli.github.com/packages stable main\" \
            | sudo tee /etc/apt/sources.list.d/github-cli.list > /dev/null \
         && sudo apt-get update -y \
         && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends gh \
         && gh --version"
            .into(),
        format!(
            "sudo mkdir -p /etc/aura {ws} {data} && sudo chown \"$(id -u)\" {ws} {data}",
            ws = crate::machine_env::WORKSPACE_DIR,
            data = crate::machine_env::DATA_DIR
        ),
    ]
}

/// The aura binary the base snapshot gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuraBinary {
    /// Upload this file (a Linux build matching the machines' arch).
    Upload(PathBuf),
    /// The base packages already install it (tests).
    Installed,
}

/// What a [`SnapshotBuilder`] builds snapshots for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotSettings {
    /// This install's id, on every builder machine's install label.
    pub install: String,
    /// Size of the builder machines, part of the base fingerprint.
    pub size: MachineSize,
    /// Whether builder machines are created isolated.
    pub isolated: bool,
    /// The aura version, part of the base fingerprint.
    pub aura_version: String,
    /// The aura binary the base snapshot gets.
    pub binary: AuraBinary,
    /// Whether the build provider is asked for the cloud build first
    /// (`adopt_provider.rs`). The app always asks; only tests that model
    /// no provider turn it off. It is no user setting.
    pub request_builds: bool,
    /// Whether a start that no snapshot can host waits only for a light
    /// one (the project fetched, not built) while the full build follows
    /// in the background (`light.rs`). The app always does; tests that
    /// model the full build alone turn it off. It is no user setting.
    pub light_first: bool,
}

/// Builds and reuses snapshots.
pub struct SnapshotBuilder {
    provider: Arc<dyn VmProvider>,
    ledger: Arc<dyn VmLedger>,
    install: String,
    size: MachineSize,
    isolated: bool,
    aura_version: String,
    binary: AuraBinary,
    /// [`SnapshotSettings::light_first`].
    light_first: bool,
    /// The cloud home (`AURA_HOME/cloud`).
    home: PathBuf,
    index_path: PathBuf,
    /// The snapshot index; also guards the index file.
    index: Mutex<Option<SnapshotIndex>>,
    /// One gate per snapshot (the base, each project), held by its build
    /// for as long as that runs (`ensure.rs`): a start that needs a
    /// snapshot being built waits for that build, shown it as it runs
    /// ([`feed`]), and reuses it, so agents launched together trigger one
    /// build.
    gates: parking_lot::Mutex<HashMap<String, feed::Gate>>,
    /// Each project's last build that failed for the code, refused again
    /// at the same commit ([`source`]).
    failed: parking_lot::Mutex<HashMap<String, source::FailedBuild>>,
    /// The projects whose next snapshot builds in the background
    /// ([`reuse`]).
    rebuilding: tokio::sync::watch::Sender<HashSet<String>>,
    /// The cloud build the last base build refused, refused again until
    /// it changes ([`refused`])
    refused: parking_lot::Mutex<Option<refused::RefusedBinary>>,
    /// Rebuilds of the cloud build ([`cloud_build`])
    cloud_build: cloud_build::CloudBuild,
    /// The builders this hub's builds are on, never resumed by another
    /// build ([`resume`]).
    busy: resume::BusyBuilders,
}

impl SnapshotBuilder {
    /// A builder keeping its index in `home` (`AURA_HOME/cloud`), where
    /// [`cloud_binary_path`] also lives.
    #[must_use]
    pub fn new(
        provider: Arc<dyn VmProvider>,
        ledger: Arc<dyn VmLedger>,
        settings: SnapshotSettings,
        home: PathBuf,
    ) -> Self {
        let SnapshotSettings {
            install,
            size,
            isolated,
            aura_version,
            binary,
            request_builds,
            light_first,
        } = settings;
        // Tests never run the real script: a stand-in binary older than
        // the test executable would start a cargo build.
        let script = if cfg!(test) {
            None
        } else {
            cloud_build::source_script()
        };
        let adopter =
            adopt::Adopter::new(Arc::clone(&provider), install.clone()).requesting(request_builds);
        Self {
            provider,
            ledger,
            install,
            size,
            isolated,
            aura_version,
            binary,
            light_first,
            index_path: home.join("snapshots.json"),
            home,
            index: Mutex::new(None),
            gates: parking_lot::Mutex::default(),
            failed: parking_lot::Mutex::default(),
            rebuilding: tokio::sync::watch::Sender::new(HashSet::new()),
            refused: parking_lot::Mutex::default(),
            cloud_build: cloud_build::CloudBuild::new(script).adopting(adopter),
            busy: parking_lot::Mutex::default(),
        }
    }

    /// [`Self::new`], rebuilding the cloud build with `script` (tests).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn rebuilding_with(mut self, script: PathBuf) -> Self {
        self.cloud_build = cloud_build::CloudBuild::new(Some(script));
        self
    }

    /// The gate of snapshot `key` ([`Self::gates`]).
    fn gate(&self, key: &str) -> feed::Gate {
        self.gates
            .lock()
            .entry(key.to_string())
            .or_default()
            .clone()
    }

    /// Delete a project's snapshot and forget it.
    ///
    /// # Errors
    ///
    /// When boxd refuses the delete.
    pub async fn remove_project(&self, project_id: &str) -> CloudResult<()> {
        self.provider
            .delete_snapshot(&names::project_snapshot(project_id))
            .await?;
        self.forget(project_id).await
    }
}

#[cfg(test)]
mod base_key_tests;
#[cfg(test)]
mod build_once_tests;
#[cfg(test)]
mod choice_tests;
#[cfg(test)]
mod cloud_build_cap_tests;
#[cfg(test)]
mod last_tests;
#[cfg(test)]
mod light_tests;
#[cfg(test)]
mod pending_tests;
#[cfg(test)]
mod refused_tests;
#[cfg(test)]
mod repos_tests;
#[cfg(test)]
mod resume_tests;
#[cfg(test)]
mod reuse_tests;
#[cfg(test)]
mod test_git;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod thin_tests;
#[cfg(test)]
mod watch_tests;
