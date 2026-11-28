//! Bringing an old node up to the hub's aura without cutting off a turn
//! ([`CloudHub::update_outdated_node`]).
//!
//! ## Invariants
//!
//! - One update of an agent's node at a time: a second call waits for
//!   the first, then finds the node current.
//! - No restart while a turn may run there:
//!   - one this hub or an earlier one asked for (its mark, kept until
//!     the run is known to have ended);
//!   - work this hub counts on the machine (the fleet's busy count,
//!     checked and taken under one lock, [`crate::fleet::VmFleet::update_node`]);
//!   - anything the node itself runs, a turn it started for mail
//!     included: the node is asked (`/v1/cloud/processes`), and a node
//!     too old to answer counts as idle only once its hub socket has
//!     reported what it runs.
//! - When any of that can't be told, the node stays as it is until a
//!   later turn.

use std::sync::Arc;

use super::{CloudHub, TurnAsk};
use crate::boot::BootReporter;
use crate::fleet::NodeUpdate;

/// Why a node runs something, or can't be told not to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NodeActivity {
    /// Nothing runs there.
    Idle,
    /// A turn or a spawned agent runs there.
    Running,
    /// The node couldn't say.
    Unknown(String),
}

impl CloudHub {
    /// Update `agent`'s node when it is older than the hub's cloud build
    /// (it lacks `git_ship`, or runs another build), nothing runs on
    /// it, and the hub has a cloud build to give it. Returns whether the
    /// node was restarted. A failure is logged and shown, and the old
    /// node keeps working.
    pub(super) async fn update_outdated_node(&self, agent: &str, boot: &BootReporter) -> bool {
        let lock = Arc::clone(self.updates.lock().entry(agent.to_string()).or_default());
        let _one_at_a_time = lock.lock().await;
        let hub_build = self.hub_build().await;
        if !self.fleet.needs_update(agent, hub_build.as_deref()) {
            return false;
        }
        if self.turn_marked(agent) {
            tracing::info!(%agent, "not updating an old cloud node: a turn is marked under way there");
            return false;
        }
        match self.node_activity(agent).await {
            NodeActivity::Idle => {}
            NodeActivity::Running => {
                tracing::info!(%agent, "not updating an old cloud node: it runs a turn of its own");
                return false;
            }
            NodeActivity::Unknown(why) => {
                tracing::info!(%agent, %why, "not updating an old cloud node: can't tell whether it runs a turn");
                return false;
            }
        }
        self.install_build(agent, boot).await
    }

    /// What `agent`'s node runs: by its own answer, else, for a node too
    /// old to give one, by what its hub socket last reported.
    pub(super) async fn node_activity(&self, agent: &str) -> NodeActivity {
        let node = match self.node(agent) {
            Ok(node) => node,
            Err(err) => return NodeActivity::Unknown(err.to_string()),
        };
        match node.processes().await {
            Ok(Some(rows)) if rows.iter().any(|row| row.is_running()) => NodeActivity::Running,
            Ok(Some(_)) => NodeActivity::Idle,
            Ok(None) => self.reported_activity(agent),
            Err(err) => NodeActivity::Unknown(err.to_string()),
        }
    }

    /// What `agent`'s node last reported on its hub socket: unknown
    /// until the socket said anything since it opened.
    fn reported_activity(&self, agent: &str) -> NodeActivity {
        match self.reported_running(agent) {
            Some(true) => NodeActivity::Running,
            Some(false) => NodeActivity::Idle,
            None => NodeActivity::Unknown("its hub socket hasn't reported what runs there".into()),
        }
    }

    /// Put the hub's cloud build on `agent`'s machine and restart its
    /// node, as [`crate::fleet::VmFleet::update_node`] does.
    async fn install_build(&self, agent: &str, boot: &BootReporter) -> bool {
        let binary = match self.snapshots.local_binary().await {
            Ok(Some(binary)) => binary,
            Ok(None) => return false,
            Err(err) => {
                tracing::warn!(%agent, error = %err, "no aura build to update an old cloud node with");
                return false;
            }
        };
        if let Err(err) = binary.ensure_loads_on_machines(&self.home) {
            tracing::warn!(%agent, error = %err, "the hub's aura build can't run on the machines");
            return false;
        }
        match self.fleet.update_node(agent, binary.bytes, boot).await {
            Ok(update) => update == NodeUpdate::Updated,
            Err(err) => {
                tracing::warn!(%agent, error = %err, "could not update an old cloud node");
                boot.fact("node", format!("update failed, kept the old node: {err}"));
                false
            }
        }
    }
}

/// The tools an outdated node's agents can't use: an older aura may lack
/// the guards on what a commit takes (the hub's seeded files) and pushes
/// without the merge queue's marker.
pub const COMMIT_TOOLS: &[&str] = &[
    "git_commit",
    "git_commit_push",
    "git_ship",
    "git_start_task",
];

/// The digest of the hub's cloud build, and the file's size and time it
/// was read at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BuildSeen {
    len: u64,
    modified: std::time::SystemTime,
    digest: String,
}

impl CloudHub {
    /// The digest of the cloud build the hub gives machines; `None` when
    /// it uploads none or can't read it. Read again only when the file's
    /// size or time changed.
    pub(super) async fn hub_build(&self) -> Option<String> {
        let path = self.snapshots.binary_path()?;
        let meta = tokio::fs::metadata(&path).await.ok()?;
        let (len, modified) = (meta.len(), meta.modified().ok()?);
        if let Some(seen) = self.hub_build.lock().clone() {
            if seen.len == len && seen.modified == modified {
                return Some(seen.digest);
            }
        }
        warn_if_older_than_hub(&path, modified);
        let reading = path.clone();
        let digest = tokio::task::spawn_blocking(move || crate::snapshots::binary_digest(&reading))
            .await
            .ok()?
            .map_err(|err| tracing::warn!(path = %path.display(), error = %err, "could not read the cloud build"))
            .ok()?;
        *self.hub_build.lock() = Some(BuildSeen {
            len,
            modified,
            digest: digest.clone(),
        });
        Some(digest)
    }

    /// Whether `agent`'s node can commit and ship this turn: it offers
    /// `git_ship` and isn't outdated against the hub's cloud build as last
    /// read ([`Self::hub_build`]; none read yet counts as nothing to
    /// compare). No file is read here.
    #[must_use]
    pub fn node_ships(&self, agent: &str) -> bool {
        let hub_build = self
            .hub_build
            .lock()
            .as_ref()
            .map(|seen| seen.digest.clone());
        !self.fleet.node_outdated(agent, hub_build.as_deref())
    }

    /// When `agent`'s node is still older than the hub's cloud build (the
    /// update couldn't run), turn its commit and ship tools off for
    /// `ask` and say why in its prompt.
    pub(super) async fn hold_back_commit_tools(&self, agent: &str, ask: &mut TurnAsk) {
        let hub_build = self.hub_build().await;
        if !self.fleet.node_outdated(agent, hub_build.as_deref()) {
            return;
        }
        for tool in COMMIT_TOOLS {
            if !ask.tools_off.iter().any(|off| off == tool) {
                ask.tools_off.push((*tool).to_string());
            }
        }
        let note = outdated_note(
            self.fleet.node_build(agent).as_deref(),
            hub_build.as_deref(),
        );
        tracing::warn!(%agent, "an outdated cloud node runs a turn without its commit tools");
        ask.system_prompt = Some(match ask.system_prompt.take() {
            Some(prompt) => format!("{prompt}\n\n{note}"),
            None => note,
        });
    }
}

/// What the agent of an outdated node is told.
#[must_use]
pub fn outdated_note(node: Option<&str>, hub: Option<&str>) -> String {
    let builds = match (node, hub) {
        (Some(node), Some(hub)) => format!(" (build {node}; the hub's is {hub})"),
        (None, Some(hub)) => format!(" (the hub's build is {hub})"),
        _ => String::new(),
    };
    format!(
        "<outdated_machine>\nThis machine runs an older aura than the hub{builds}, so its commit \
         and ship tools (git_commit, git_commit_push, git_ship, git_start_task) are off for \
         this turn: an old aura can commit files it must leave out. Keep working and leave your \
         changes uncommitted; don't commit or push by other means. The hub updates this machine \
         before a turn once nothing runs on it. If it has no newer cloud build, the user \
         rebuilds it with scripts/build-cloud-binary.sh. Say so in your report.\n</outdated_machine>"
    )
}

/// Warn when the cloud build at `path` is older than the hub itself: it
/// may lack what the hub's machines need. A heads-up only, since a build
/// made from older code can't be told from its file.
fn warn_if_older_than_hub(path: &std::path::Path, modified: std::time::SystemTime) {
    let hub = std::env::current_exe()
        .and_then(std::fs::metadata)
        .and_then(|meta| meta.modified());
    if hub.is_ok_and(|hub| hub > modified) {
        tracing::warn!(
            path = %path.display(),
            "the cloud build is older than this hub; rebuild it with scripts/build-cloud-binary.sh"
        );
    }
}
