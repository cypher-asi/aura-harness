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
//!   later turn. A node too old to say counts as idle, with no turn
//!   mark, once this hub has seen a run of it end, or after
//!   [`UNKNOWN_IDLE_AFTER`] of not knowing: otherwise such a machine
//!   could never be updated without a recall.
//! - It is tried before each turn and again right after each turn ends
//!   ([`CloudHub::run_turn`]), when the turn mark is gone and the run is
//!   known over, so an update a rebuild made due needs no idle moment
//!   to be caught before a turn.
//! - A new machine that would get the hub's build while the cloud build
//!   rebuilds waits for the rebuild, up to [`REBUILD_WAIT`]
//!   ([`CloudHub::await_rebuilt_build`]): it gets the build once, not
//!   the one being replaced now and the rebuilt one before a later turn.

use std::sync::Arc;

use super::update_outcome::Outcome;
use super::{CloudHub, TurnAsk};
use crate::boot::{BootReporter, BootStage};

/// What a turn on a node left old goes without, said with each stage the
/// update skips ([`CloudHub::hold_back_commit_tools`]).
const TOOLS_OFF: &str = "commit tools stay off until it is updated";

/// The stages an update of an outdated node runs, in order.
pub(super) const UPDATE_STAGES: [BootStage; 6] = [
    BootStage::CheckVersion,
    BootStage::UploadBuild,
    BootStage::CheckBuild,
    BootStage::InstallBuild,
    BootStage::RestartNode,
    BootStage::Reclaim,
];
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
            // Current: an earlier failure no longer holds.
            self.record_update(agent, Outcome::Done);
            return false;
        }
        // Only an update that may happen shows: every turn of a current
        // node would otherwise list stages it never runs.
        boot.plan(&UPDATE_STAGES);
        // Holding off is a finding of the check, not its failure.
        let held = boot
            .run(BootStage::CheckVersion, async {
                Ok::<_, std::convert::Infallible>(self.why_not_update(agent).await)
            })
            .await;
        if let Ok(Some(why)) = held {
            let why = format!("{why}; {TOOLS_OFF}");
            for stage in &UPDATE_STAGES[1..] {
                boot.skip(*stage, why.clone());
            }
            return false;
        }
        self.install_build(agent, boot).await
    }

    /// Why `agent`'s outdated node can't be updated now, if it can't:
    /// a turn runs, or may run, there.
    async fn why_not_update(&self, agent: &str) -> Option<String> {
        let why = if self.turn_marked(agent) {
            "a turn is marked under way there".to_string()
        } else {
            match self.node_activity(agent).await {
                NodeActivity::Idle => return None,
                NodeActivity::Running => "it runs a turn of its own".to_string(),
                NodeActivity::Unknown(why) => format!("can't tell whether it runs a turn ({why})"),
            }
        };
        tracing::info!(%agent, %why, "not updating an old cloud node now");
        Some(format!("not updated now: {why}"))
    }

    /// The update tried right after a turn of `agent` ended
    /// ([`CloudHub::run_turn`]). Its end was seen ([`Self::saw_run_end`])
    /// and its mark ended, so an old node that can't say what it runs
    /// counts as idle here. Returns whether the node was restarted.
    pub(super) async fn update_after_turn(&self, agent: &str) -> bool {
        self.update_outdated_node(agent, &BootReporter::none())
            .await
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

    /// What `agent`'s node last reported on its hub socket. With no
    /// report, idle when [`Self::quiet_enough`] says so, else unknown.
    fn reported_activity(&self, agent: &str) -> NodeActivity {
        match self.reported_running(agent) {
            Some(true) => NodeActivity::Running,
            Some(false) => NodeActivity::Idle,
            None if self.quiet_enough(agent, std::time::Instant::now()) => NodeActivity::Idle,
            None => NodeActivity::Unknown("its hub socket hasn't reported what runs there".into()),
        }
    }

    /// Whether a node that can't say what it runs counts as idle (the
    /// caller checked there is no turn mark): this hub saw a run of it
    /// end, or it has been unknown for [`UNKNOWN_IDLE_AFTER`] since the
    /// hub first asked.
    pub(super) fn quiet_enough(&self, agent: &str, now: std::time::Instant) -> bool {
        let mut quiet = self.quiet.lock();
        let entry = quiet.entry(agent.to_string()).or_insert(Quiet {
            unknown_since: now,
            run_ended: false,
        });
        entry.run_ended || now.duration_since(entry.unknown_since) >= UNKNOWN_IDLE_AFTER
    }

    /// Forget what this hub knew of `agent`'s old node: it was recalled,
    /// or its machine is gone, so a machine it is placed on next starts
    /// unknown, not idle.
    pub(super) fn forget_quiet(&self, agent: &str) {
        self.quiet.lock().remove(agent);
    }

    /// This hub saw a run of `agent`'s node end.
    pub(super) fn saw_run_end(&self, agent: &str) {
        self.quiet
            .lock()
            .entry(agent.to_string())
            .and_modify(|quiet| quiet.run_ended = true)
            .or_insert(Quiet {
                unknown_since: std::time::Instant::now(),
                run_ended: true,
            });
    }

    /// Put the hub's cloud build on `agent`'s machine and restart its
    /// node, as [`crate::fleet::VmFleet::update_node`] does.
    async fn install_build(&self, agent: &str, boot: &BootReporter) -> bool {
        let (restarted, outcome) = self.try_install(agent, boot).await;
        if let Some(outcome) = outcome {
            self.record_update(agent, outcome);
        }
        restarted
    }

    /// [`Self::install_build`]'s try, each step shown on `boot`: whether
    /// the node was restarted, and how it went: done, failed (the old node
    /// kept), or neither (`None`: its machine works right now).
    async fn try_install(&self, agent: &str, boot: &BootReporter) -> (bool, Option<Outcome>) {
        // Still old: its turn runs without the commit tools.
        let skip_rest = |why: String, failed: bool| {
            let shown = format!("{why}; {TOOLS_OFF}");
            for stage in &UPDATE_STAGES[1..] {
                boot.skip(*stage, shown.clone());
            }
            (false, failed.then_some(Outcome::Failed(why)))
        };
        let binary = match self.snapshots.local_binary().await {
            Ok(Some(binary)) => binary,
            Ok(None) => return skip_rest("the hub has no cloud build to give it".into(), true),
            Err(err) => {
                tracing::warn!(%agent, error = %err, "no aura build to update an old cloud node with");
                return skip_rest(format!("the hub's cloud build can't be read: {err}"), true);
            }
        };
        if let Err(err) = binary.ensure_loads_on_machines(&self.home) {
            tracing::warn!(%agent, error = %err, "the hub's aura build can't run on the machines");
            return skip_rest(
                format!("the hub's cloud build can't run there: {err}"),
                true,
            );
        }
        match self.fleet.update_node(agent, binary.bytes, boot).await {
            Ok(NodeUpdate::Updated) => (true, Some(Outcome::Done)),
            Ok(NodeUpdate::Current) => {
                for stage in &UPDATE_STAGES[1..] {
                    boot.skip(*stage, "it runs the hub's build already".to_string());
                }
                (false, Some(Outcome::Done))
            }
            Ok(NodeUpdate::Busy) => skip_rest("its machine works right now".into(), false),
            Err(err) => {
                tracing::warn!(%agent, error = %err, "could not update an old cloud node");
                boot.fact("node", format!("update failed, kept the old node: {err}"));
                (
                    false,
                    Some(Outcome::Failed(format!("the update failed: {err}"))),
                )
            }
        }
    }
}

/// How long a node that can't say what it runs stays unknown, with no
/// turn mark and no run seen ending, before it counts as idle.
pub(super) const UNKNOWN_IDLE_AFTER: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// What the hub knows of a node too old to say what it runs.
#[derive(Debug, Clone, Copy)]
pub(super) struct Quiet {
    /// When the hub first couldn't tell
    unknown_since: std::time::Instant,
    /// Whether it saw a run of the node end
    run_ended: bool,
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
        self.snapshots.rebuild_binary_if_stale(&path, modified);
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

    /// Whether the cloud build is no longer the one the last base build
    /// refused, or none is refused: starts that failed for it may try
    /// again. Reads the file only when its size or time changed.
    pub async fn cloud_binary_changed(&self) -> bool {
        let Some(refused) = self.snapshots.refused_binary() else {
            return true;
        };
        self.hub_build()
            .await
            .is_none_or(|digest| digest != refused)
    }

    /// Where the rebuild of the cloud build under way writes its output,
    /// while one runs.
    #[must_use]
    pub fn cloud_binary_rebuild_log(&self) -> Option<std::path::PathBuf> {
        self.snapshots.binary_rebuild_log()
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
        self.fleet.node_can_commit(agent, hub_build.as_deref())
    }

    /// When `agent`'s node is still older than the hub's cloud build (the
    /// update couldn't run), turn its commit and ship tools off for
    /// `ask` and say why in its prompt.
    pub(super) async fn hold_back_commit_tools(&self, agent: &str, ask: &mut TurnAsk) {
        // An update of this node may be under way (the one right after
        // its last turn): wait for it, so the decision reads the build
        // the restarted node reported, not the one from before it.
        let lock = Arc::clone(self.updates.lock().entry(agent.to_string()).or_default());
        let _after_any_update = lock.lock().await;
        let hub_build = self.hub_build().await;
        let decision = ToolsDecision {
            node_build: self.fleet.node_build(agent),
            hub_build: hub_build.clone(),
            offers_ship: self
                .fleet
                .node_offers(agent, aura_core_protocol::cloud::SHIP_TOOL),
            on: self.fleet.node_can_commit(agent, hub_build.as_deref()),
        };
        tracing::info!(%agent, decision = %decision.line(), "cloud turn's commit tools");
        let mut note = decision.note();
        if !decision.on {
            for tool in COMMIT_TOOLS {
                if !ask.tools_off.iter().any(|off| off == tool) {
                    ask.tools_off.push((*tool).to_string());
                }
            }
            note.push_str("\n\n");
            note.push_str(&outdated_note(
                decision.node_build.as_deref(),
                hub_build.as_deref(),
            ));
        }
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
         before a turn once nothing runs on it. A cloud build older than the hub is \
         rebuilt by the hub itself (scripts/build-cloud-binary.sh). Say so in your report.\n</outdated_machine>"
    )
}

/// How a cloud turn's commit tools were decided, as the hub logs it and
/// the agent's prompt shows it, so a stuck agent can say why itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolsDecision {
    /// The build the node reported at its last claim
    pub node_build: Option<String>,
    /// The hub's cloud build
    pub hub_build: Option<String>,
    /// Whether the node offered `git_ship` at its last claim
    pub offers_ship: bool,
    /// Whether the commit tools are on
    pub on: bool,
}

impl ToolsDecision {
    /// Why the tools are on or off.
    #[must_use]
    pub fn reason(&self) -> &'static str {
        match (self.on, self.offers_ship, self.node_build.is_some()) {
            (true, _, _) if self.node_build == self.hub_build => "the node runs the hub's build",
            (true, _, true) => "the node reports a build, so it has the commit guards; it updates when idle",
            (true, _, false) => "the hub has no cloud build to compare",
            (false, false, _) => "the node's last claim offered no git_ship (an old node, or an unreadable claim answer)",
            (false, true, _) => "the node's last claim reported no build (older than the build check)",
        }
    }

    /// One line: both builds, git_ship, on or off, and why.
    #[must_use]
    pub fn line(&self) -> String {
        format!(
            "node build {}, hub build {}, git_ship offered: {}, commit tools {}: {}",
            self.node_build.as_deref().unwrap_or("none"),
            self.hub_build.as_deref().unwrap_or("none"),
            if self.offers_ship { "yes" } else { "no" },
            if self.on { "on" } else { "off" },
            self.reason()
        )
    }

    /// The `<commit_tools>` note the turn's prompt carries.
    #[must_use]
    pub fn note(&self) -> String {
        format!(
            "<commit_tools>\nThe hub decided this turn's commit tools: {}. If they are off \
             and you were asked why, quote this line.\n</commit_tools>",
            self.line()
        )
    }
}

/// How long a start waits for the cloud build to finish rebuilding
/// before its new machine gets the build there is: longer than a
/// rebuild after a change to the source usually takes.
pub(super) const REBUILD_WAIT: std::time::Duration = std::time::Duration::from_secs(5 * 60);

impl CloudHub {
    /// Wait under [`BootStage::Snapshot`] for the cloud build to finish
    /// rebuilding, when a new machine made from a snapshot with build
    /// `made_with` would get the hub's build before its first claim
    /// ([`Self::build_to_install`]): it then gets the rebuilt one. Gives
    /// up after [`REBUILD_WAIT`], when it gets the build there is. The
    /// hub's build is read first, which starts a rebuild that is due.
    pub(super) async fn await_rebuilt_build(&self, made_with: Option<&str>, boot: &BootReporter) {
        let Some(hub_build) = self.hub_build().await else {
            return;
        };
        if made_with == Some(hub_build.as_str()) {
            return;
        }
        let Some(log) = self.snapshots.binary_rebuild_log() else {
            return;
        };
        let rebuilt = boot
            .wait(
                BootStage::Snapshot,
                format!(
                    "waiting for the cloud binary to finish rebuilding, so this machine \
                     starts on the new aura build (log: {})",
                    log.display()
                ),
                Some(REBUILD_WAIT),
                tokio::time::timeout(REBUILD_WAIT, self.snapshots.binary_rebuilt()),
            )
            .await;
        if rebuilt.is_err() {
            boot.log(
                BootStage::Snapshot,
                false,
                format!(
                    "the cloud binary is still rebuilding after {} minutes; this machine \
                     starts on aura {hub_build} and is updated before a later turn",
                    REBUILD_WAIT.as_secs() / 60
                ),
            );
        }
    }

    /// The hub's aura build to install on a new machine before its first
    /// claim, when the snapshot it starts from has another (`made_with`):
    /// its first turn then needn't wait for an update. `None` when they
    /// match, when the hub uploads no build, or when it can't run there.
    pub(super) async fn build_to_install(&self, made_with: Option<&str>) -> Option<Vec<u8>> {
        let hub_build = self.hub_build().await?;
        if made_with == Some(hub_build.as_str()) {
            return None;
        }
        let binary = match self.snapshots.local_binary().await {
            Ok(Some(binary)) => binary,
            Ok(None) => return None,
            Err(err) => {
                tracing::warn!(error = %err, "no aura build to start a new machine with");
                return None;
            }
        };
        if let Err(err) = binary.ensure_loads_on_machines(&self.home) {
            tracing::warn!(error = %err, "the hub's aura build can't run on the machines");
            return None;
        }
        Some(binary.bytes)
    }
}
