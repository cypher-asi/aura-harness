//! Members' unshipped work, kept on the remote as checkpoints
//! (`docs/unshipped-work.md`): taken after commits, at the end of turns,
//! on a timer and before destructive transitions ([`service`],
//! [`guard`]); restored on a new machine or worktree before the member's
//! next turn ([`restore`]); shown to coordinators ([`book`]).
//!
//! ## Invariants
//!
//! - Only channel members are checkpointed: on their own worktree here
//!   (never the user's checkout) or on their cloud machine.
//! - One checkpoint of a member at a time; triggers that come meanwhile
//!   make one more after it, not one each.
//! - Every checkpoint, failure, restore, blocked transition and accepted
//!   loss is logged with `member = <hex>` and the commit ids, so
//!   `member_log source=app` finds it (R8).
//! - Nothing here runs git or the network on the event loop.

pub(crate) mod archive;
pub(crate) mod book;
pub(crate) mod cleanup;
pub(crate) mod config;
pub(crate) mod guard;
pub(crate) mod observe;
pub(crate) mod restore;
pub(crate) mod service;

#[cfg(test)]
mod tests;

pub(crate) use config::CheckpointConfig;
pub(crate) use guard::{guard, Transition};
pub(crate) use service::{start, trigger, Why};

use crate::event_loop::subagents::{lock, AgentHub};
use crate::isolation::member::{is_member_worktree, member_worktree_root};
use aura_core_types::AgentId;
use aura_engine_cloud::hub::{CheckpointResult, CloudHub};
use aura_exec_tools::git_tool::checkpoint::{checkpoint, CheckpointRequest, FailKind, Failed};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// Longest a checkpoint of a cloud machine may take, its retries included.
pub(crate) const CLOUD_LIMIT: Duration = Duration::from_secs(240);

/// What the hub keeps for checkpoints, in [`crate::event_loop::coordinator_view::Coordinated`].
#[derive(Default)]
pub(crate) struct Checkpoints {
    /// What is known of each member's work
    pub(crate) book: book::CheckpointBook,
    /// The cloud hub, once connected
    cloud: Mutex<Option<Weak<CloudHub>>>,
    /// Where triggers go, once the service runs
    triggers: Mutex<Option<tokio::sync::mpsc::UnboundedSender<(AgentId, Why)>>>,
    /// One checkpoint of a member at a time
    running: Mutex<HashMap<AgentId, Arc<tokio::sync::Mutex<()>>>>,
    /// Members whose worktree was checked for a restore this run
    pub(crate) restored: Mutex<std::collections::HashSet<AgentId>>,
    /// Agents whose `/archive` was refused for unsaved work, and when
    archive_confirms: Mutex<HashMap<AgentId, std::time::Instant>>,
    /// Landings already observed for checkpoint cleanup this run.
    landings: cleanup::Landings,
    /// Last reason given for retaining each finished member, until rechecked clean.
    finish_notices: Mutex<HashMap<AgentId, String>>,
}

/// Where a member's work lives.
#[derive(Clone)]
pub(crate) enum Place {
    /// A member worktree here
    Local(PathBuf),
    /// Its cloud machine
    Cloud(Arc<CloudHub>),
}

/// The cloud hub connected now, `cloud` on `hub`: checkpoints of cloud
/// members go through it from now on.
pub(crate) fn attach_cloud(hub: &AgentHub, cloud: &Arc<CloudHub>) {
    *lock(&hub.coordinated.checkpoints.cloud) = Some(Arc::downgrade(cloud));
}

/// The cloud hub, if one is connected.
pub(crate) fn cloud_of(hub: &AgentHub) -> Option<Arc<CloudHub>> {
    lock(&hub.coordinated.checkpoints.cloud).as_ref()?.upgrade()
}

/// Where `member`'s work lives, when it is a channel member whose work
/// is checkpointed: its cloud machine, else its own member worktree.
pub(crate) fn place_of(hub: &AgentHub, member: AgentId) -> Option<Place> {
    if !lock(&hub.channel_members).contains(&member) {
        return None;
    }
    if let Some(cloud) = cloud_of(hub).filter(|cloud| cloud.is_placed(member)) {
        return Some(Place::Cloud(cloud));
    }
    let registry = lock(&hub.registry);
    let folder = registry.project_folder(member)?;
    let data_dir = registry.data_dir();
    is_member_worktree(data_dir, &folder)
        .then(|| Place::Local(member_worktree_root(data_dir, &folder)))
        .filter(|place| matches!(place, Place::Local(root) if root.join(".git").exists()))
}

/// `member`'s project's checkpoint settings.
pub(crate) fn config_of(hub: &AgentHub, member: AgentId) -> CheckpointConfig {
    let folder = lock(&hub.registry)
        .project_of(member)
        .map(|project| project.folder.clone());
    folder.map_or_else(CheckpointConfig::default, |folder| {
        CheckpointConfig::load(&folder)
    })
}

/// What becomes of `member`'s cloud machine destroyed without a copy
/// (R5.1): kept for its project's recovery window when its work isn't
/// confirmed saved (as its project's `keep_machines` says), else
/// destroyed. Read after the checkpoint taken before the destroy.
pub(crate) fn machine_end(hub: &AgentHub, member: AgentId) -> aura_engine_cloud::fleet::MachineEnd {
    let covered = hub.coordinated.checkpoints.book.covered(member);
    config::machine_end(&config_of(hub, member), covered)
}

/// Checkpoint `member`'s work now, one at a time, for `why`, and record
/// it. A sleeping machine is woken only when `wake`. `None` when `member`
/// has no work that is checkpointed, or the try was skipped.
pub(crate) async fn checkpoint_member(
    hub: &AgentHub,
    member: AgentId,
    why: Why,
    wake: bool,
) -> Option<CheckpointResult> {
    let place = place_of(hub, member)?;
    let config = config_of(hub, member);
    let gate = Arc::clone(
        lock(&hub.coordinated.checkpoints.running)
            .entry(member)
            .or_default(),
    );
    let _one = gate.lock().await;
    let result = match place {
        Place::Local(root) => {
            let request = CheckpointRequest {
                max_bytes: config.max_checkpoint_mb.saturating_mul(1024 * 1024),
                ..CheckpointRequest::new(member.to_hex())
            };
            checkpoint(&root, &request).await
        }
        Place::Cloud(cloud) => {
            cloud
                .checkpoint_work(member, config.max_checkpoint_mb, wake, CLOUD_LIMIT)
                .await
        }
    };
    if matches!(&result, Err(failed) if failed.kind == FailKind::Skipped) {
        return None;
    }
    let now = aura_core_types::time::now_ms();
    let flagged = hub
        .coordinated
        .checkpoints
        .book
        .record(member, &result, now, config);
    audit(member, why, &result);
    if !flagged.is_empty() {
        service::tell_flagged(hub, member, &flagged).await;
    }
    Some(result)
}

/// Write how `member`'s checkpoint for `why` went to the app log.
pub(crate) fn audit(member: AgentId, why: Why, result: &CheckpointResult) {
    let member = member.to_hex();
    let why = why.as_str();
    match result {
        Ok(saved) => tracing::info!(
            %member, why, sha = %saved.sha, head = %saved.head, branch = %saved.branch,
            unchanged = saved.unchanged, regressed = saved.regressed,
            skipped = saved.skipped.len(), flagged = saved.flagged.len(),
            "Checkpoint of a member's work confirmed"
        ),
        Err(failed) => tracing::warn!(
            %member, why, kind = failed.kind.as_str(), head = failed.head.as_deref().unwrap_or("-"),
            ahead = failed.ahead.len(), dirty = failed.dirty.len(), error = %failed.message,
            "Checkpoint of a member's work failed"
        ),
    }
}

/// `member`'s work as `get_agent_state`, `list_agents` and
/// `channel_tasks` show it (R4.1); `None` before its first checkpoint.
pub(crate) fn work_json(hub: &AgentHub, member: AgentId) -> Option<serde_json::Value> {
    let now = aura_core_types::time::now_ms();
    let working = hub.is_working(member);
    hub.coordinated.checkpoints.book.json(member, now, working)
}

/// What `<members_now>` and the member's row say when its work is at
/// risk (R4.2).
pub(crate) fn at_risk_line(hub: &AgentHub, member: AgentId) -> Option<String> {
    let now = aura_core_types::time::now_ms();
    let working = hub.is_working(member);
    hub.coordinated
        .checkpoints
        .book
        .at_risk_line(member, now, working)
}

/// What a failed checkpoint left unsaved, in a sentence.
pub(crate) fn unsaved_text(failed: &Failed) -> String {
    let list = |items: &[String]| -> String {
        let shown: Vec<&str> = items.iter().take(10).map(|s| s.trim()).collect();
        let more = items.len().saturating_sub(shown.len());
        let tail = if more > 0 {
            format!(", and {more} more")
        } else {
            String::new()
        };
        format!("{}{tail}", shown.join("; "))
    };
    let mut text = format!(
        "its work couldn't be saved ({}: {})",
        failed.kind.as_str(),
        failed.message.chars().take(200).collect::<String>()
    );
    if failed.branch.is_none() {
        text.push_str("; what it holds couldn't be read");
    }
    if !failed.ahead.is_empty() {
        text.push_str(&format!(
            "; {} unpushed commit(s): {}",
            failed.ahead.len(),
            list(&failed.ahead)
        ));
    }
    if !failed.dirty.is_empty() {
        text.push_str(&format!(
            "; {} changed file(s): {}",
            failed.dirty.len(),
            list(&failed.dirty)
        ));
    }
    text
}
