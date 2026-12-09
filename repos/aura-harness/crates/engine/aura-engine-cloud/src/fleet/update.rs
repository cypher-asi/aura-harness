//! Bringing an existing machine's node up to the hub's aura.
//!
//! A machine runs the aura its snapshot had when it was made. One made
//! before the merge queue has no `git_ship` and puts no queue marker in
//! its pushes, so its agents can't ship through the queue. When such a
//! node is about to start a turn, and nothing runs on it, the hub uploads
//! its own cloud build, restarts the node and claims it again
//! ([`VmFleet::update_node`]). The node keeps its store on disk, so the
//! agent's conversation survives the restart.
//!
//! ## Invariants
//!
//! - Never while the machine does work this hub counts (`busy > 0`),
//!   and the check and the update's own busy count are taken under one
//!   lock, so nothing this hub starts can begin meanwhile. The update
//!   counts as work on the machine until it is done.
//! - Work the hub doesn't count (a turn the node started itself, mail
//!   for an idle agent) is the caller's to rule out first, by asking the
//!   node (`CloudHub::current_node`): the fleet can't see it.
//! - The new binary is installed only once it starts on the machine
//!   (`--help`); the old one stays in place otherwise. The build it
//!   replaces is kept beside it ([`PREVIOUS_BINARY`]), so a merge queue
//!   runner whose new build fails its probation can go back to it.
//! - A failed update leaves the old node running. Its agents get the
//!   fallback ship prompt, and the hub queues their pushes itself.

use std::sync::Arc;
use std::time::Duration;

use super::claim::Accept;
use super::VmFleet;
use crate::boot::{BootReporter, BootStage};
use crate::error::{CloudError, CloudResult};
use crate::snapshots::{START_NODE, STOP_NODE};
use aura_core_protocol::cloud::SHIP_TOOL;

/// Where the new binary waits on the machine before it is installed.
pub(super) const STAGED_BINARY: &str = "/tmp/aura.update";
/// Checks the staged binary starts on the machine, before it's installed.
pub const CHECK_STAGED: &str =
    "set -e; chmod 0755 /tmp/aura.update; /tmp/aura.update --help >/dev/null";
/// Installs the staged binary once it starts on the machine, keeping the
/// build it replaces as [`PREVIOUS_BINARY`] for [`ROLL_BACK_BINARY`].
pub const INSTALL_BINARY: &str = "set -e; chmod 0755 /tmp/aura.update; \
/tmp/aura.update --help >/dev/null; \
if [ -x /usr/local/bin/aura ] && ! cmp -s /tmp/aura.update /usr/local/bin/aura; then \
sudo cp -p /usr/local/bin/aura /usr/local/bin/aura.previous; fi; \
sudo install -m 0755 /tmp/aura.update /usr/local/bin/aura; rm -f /tmp/aura.update";
/// The build an install replaced, kept on the machine.
pub const PREVIOUS_BINARY: &str = "/usr/local/bin/aura.previous";
/// Puts [`PREVIOUS_BINARY`] back in place of the node's build, once it
/// starts on the machine; fails, changing nothing, when there is none or
/// it is the build installed. The node is stopped and started around it
/// by the caller.
pub const ROLL_BACK_BINARY: &str = "set -e; p=/usr/local/bin/aura.previous; \
if [ ! -x \"$p\" ]; then echo 'no build before is kept on this machine' >&2; exit 3; fi; \
if cmp -s \"$p\" /usr/local/bin/aura; then echo 'the build before is the one installed' >&2; exit 3; fi; \
\"$p\" --help >/dev/null";
/// Installs [`PREVIOUS_BINARY`] as the node's build, after [`ROLL_BACK_BINARY`].
pub const RESTORE_PREVIOUS: &str =
    "sudo install -m 0755 /usr/local/bin/aura.previous /usr/local/bin/aura";
/// Limit on installing and restarting the node.
pub(super) const UPDATE_STEP_TIMEOUT: Duration = Duration::from_secs(180);

/// The digest of a build's bytes, as `snapshots::binary_digest` gives it
/// for its file and a node reports for its own executable.
#[must_use]
pub fn build_digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().chars().take(16).collect()
}

/// What [`VmFleet::update_node`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeUpdate {
    /// The node runs the hub's build already.
    Current,
    /// The machine works right now; the next turn tries again.
    Busy,
    /// The node runs the hub's build now.
    Updated,
}

impl VmFleet {
    /// Whether `agent`'s node offered `tool` at its last claim.
    #[must_use]
    pub fn node_offers(&self, agent: &str, tool: &str) -> bool {
        self.machines
            .lock()
            .get(agent)
            .is_some_and(|entry| entry.node_tools.iter().any(|offered| offered == tool))
    }

    /// Whether `agent`'s node named `feature` at its last claim.
    #[must_use]
    pub fn node_has(&self, agent: &str, feature: &str) -> bool {
        self.machines
            .lock()
            .get(agent)
            .is_some_and(|entry| entry.node_features.iter().any(|named| named == feature))
    }

    /// Whether `agent`'s node was claimed and is older than the hub's
    /// cloud build: it lacks `git_ship`, or its build isn't `hub_build`
    /// (the digest of that build). Without a `hub_build` only the first
    /// counts.
    #[must_use]
    pub fn node_outdated(&self, agent: &str, hub_build: Option<&str>) -> bool {
        let machines = self.machines.lock();
        machines.get(agent).is_some_and(|entry| {
            let lacks_ship = !entry.node_tools.iter().any(|tool| tool == SHIP_TOOL);
            let other_build =
                hub_build.is_some_and(|build| entry.node_build.as_deref() != Some(build));
            entry.node_token.is_some() && (lacks_ship || other_build)
        })
    }

    /// Whether `agent`'s node may commit and ship. It can't when it lacks
    /// `git_ship`, or reports no build while the hub has one to compare:
    /// it is older than #159, and may lack the guards on what a commit
    /// takes (the hub's seeded files, before #76). A node that reports a
    /// build has those guards, whichever build it is, so it keeps its
    /// tools while it waits to be updated to the hub's latest: every
    /// rebuild of the cloud build would otherwise take every machine's
    /// tools away until it is next idle.
    #[must_use]
    pub fn node_can_commit(&self, agent: &str, hub_build: Option<&str>) -> bool {
        let machines = self.machines.lock();
        machines.get(agent).is_none_or(|entry| {
            let offers_ship = entry.node_tools.iter().any(|tool| tool == SHIP_TOOL);
            let says_its_build = hub_build.is_none() || entry.node_build.is_some();
            entry.node_token.is_none() || (offers_ship && says_its_build)
        })
    }

    /// Whether `agent`'s node should get `hub_build`: it is outdated, and
    /// that build wasn't installed on it already, unless the node reports
    /// a build and it isn't that one. Only a node too old to report its
    /// build (it speaks a protocol but sends no build) is given a build
    /// once: it would look outdated after every install. An unreadable
    /// claim answer (protocol 0) is tried again. A node that reports another build after an install didn't
    /// take it (it wasn't restarted, or the claim after it failed): it is
    /// tried again.
    #[must_use]
    pub fn needs_update(&self, agent: &str, hub_build: Option<&str>) -> bool {
        let given_up = self.machines.lock().get(agent).is_some_and(|entry| {
            hub_build.is_some()
                && entry.installed_build.as_deref() == hub_build
                && entry.node_build.is_none()
                && entry.node_protocol > 0
        });
        !given_up && self.node_outdated(agent, hub_build)
    }

    /// The build `agent`'s node reported at its last claim.
    #[must_use]
    pub fn node_build(&self, agent: &str) -> Option<String> {
        self.machines
            .lock()
            .get(agent)
            .and_then(|entry| entry.node_build.clone())
    }

    /// Count the update as work on `agent`'s machine, unless other work
    /// runs there: the check and the count under one lock.
    fn begin_update(self: &Arc<Self>, agent: &str) -> Option<super::WorkGuard> {
        let idle = self
            .machines
            .lock()
            .get_mut(agent)
            .filter(|entry| entry.busy == 0)
            .map(|entry| entry.busy += 1)
            .is_some();
        idle.then(|| super::WorkGuard {
            fleet: Arc::clone(self),
            agent: agent.to_string(),
        })
    }

    /// Put `binary`, the hub's cloud build, on `agent`'s machine and
    /// restart its node on it, when its node is older than that build
    /// ([`Self::node_outdated`]) and the machine is idle.
    ///
    /// # Errors
    ///
    /// When uploading, installing, restarting or claiming fails; the old
    /// node is left as it was where the install didn't happen.
    pub async fn update_node(
        self: &Arc<Self>,
        agent: &str,
        binary: Vec<u8>,
        boot: &BootReporter,
    ) -> CloudResult<NodeUpdate> {
        let hub_build = build_digest(&binary);
        if !self.needs_update(agent, Some(&hub_build)) {
            return Ok(NodeUpdate::Current);
        }
        // Held until the update is done: nothing this hub starts there
        // meanwhile, and the machine doesn't sleep under it.
        let Some(_updating) = self.begin_update(agent) else {
            return Ok(NodeUpdate::Busy);
        };
        let machine = self
            .view(agent)
            .ok_or_else(|| CloudError::NotFound {
                what: "machine",
                name: agent.to_string(),
            })?
            .machine
            .name;
        self.put_build(&machine, (&binary, &hub_build), boot)
            .await?;
        let gate = self.claim_gate(agent);
        let _one = gate.lock().await;
        // Recorded once the claim took: a failed claim retries the update.
        self.claim_reported_as(
            BootStage::Reclaim,
            (agent, &machine),
            &[],
            Accept::Any,
            boot,
        )
        .await?;
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            entry.installed_build = Some(hub_build.clone());
        }
        tracing::info!(%agent, %machine, "cloud node updated to the hub's aura");
        Ok(NodeUpdate::Updated)
    }

    /// Upload `binary` (digest `digest`) to `machine`, showing the bytes
    /// sent, then check it starts there, install it and restart the node
    /// on it, each a stage on `boot`.
    async fn put_build(
        &self,
        machine: &str,
        (binary, digest): (&[u8], &str),
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let provider = self.provider();
        boot.run(
            BootStage::UploadBuild,
            self.stage_build(machine, (binary, digest), BootStage::UploadBuild, boot),
        )
        .await?;
        let steps = [
            (BootStage::CheckBuild, CHECK_STAGED.to_string()),
            (BootStage::InstallBuild, INSTALL_BINARY.to_string()),
            (BootStage::RestartNode, format!("{STOP_NODE}; {START_NODE}")),
        ];
        for (stage, command) in steps {
            boot.run(stage, async {
                let out = provider
                    .exec(machine, &command, None, UPDATE_STEP_TIMEOUT)
                    .await?;
                if out.success() {
                    return Ok(());
                }
                Err(CloudError::ExecFailed {
                    machine: machine.to_string(),
                    command: stage.label().to_lowercase(),
                    exit_code: out.exit_code,
                    stderr: out.stderr_summary(400),
                })
            })
            .await?;
        }
        Ok(())
    }
}

impl VmFleet {
    /// Put `binary` (digest `digest`) at `path` on `machine`, beside its
    /// installed aura, once it starts there: older builds put beside it
    /// go. Neither the installed aura nor the node is touched.
    ///
    /// # Errors
    ///
    /// When the upload or the check fails; nothing is left at `path`.
    pub(crate) async fn stage_beside(
        &self,
        machine: &str,
        (binary, digest): (&[u8], &str),
        path: &str,
    ) -> CloudResult<()> {
        let boot = BootReporter::none();
        self.stage_build(machine, (binary, digest), BootStage::UploadBuild, &boot)
            .await?;
        let prefix = path.rsplit_once('-').map_or(path, |(prefix, _)| prefix);
        let command = format!(
            "set -e; chmod 0755 {STAGED_BINARY}; {STAGED_BINARY} --help >/dev/null; \
             rm -f {prefix}-*; mv {STAGED_BINARY} {path}"
        );
        let out = self
            .provider()
            .exec(machine, &command, None, UPDATE_STEP_TIMEOUT)
            .await?;
        if out.success() {
            return Ok(());
        }
        Err(CloudError::ExecFailed {
            machine: machine.to_string(),
            command: "put the hub's build beside its aura".to_string(),
            exit_code: out.exit_code,
            stderr: out.stderr_summary(400),
        })
    }
}
