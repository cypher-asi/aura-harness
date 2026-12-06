//! Deleting checkpoint refs once nothing needs them (R7.1): a branch's
//! refs once it lands through the merge queue, and an archived member's
//! once its project's recovery window (`keep_days`) is over.

use super::config_of;
use crate::event_loop::subagents::{lock, AgentHub};
use aura_core_types::AgentId;
use aura_exec_merge_queue::{MergeEntry, MergeStatus};
use aura_exec_tools::git_tool::checkpoint::{delete_refs, Which};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The landings seen, by entry id, and the repos seen once.
#[derive(Default)]
pub(crate) struct Landings {
    seen: Mutex<(HashSet<String>, HashSet<PathBuf>)>,
}

impl Landings {
    /// The branches of `entries` that landed since the queue of the repo
    /// at `top` was last looked at. The first look only notes them:
    /// landings from before this run are left to the archive sweep.
    pub(crate) fn new_landings(&self, top: &Path, entries: &[MergeEntry]) -> Vec<String> {
        let mut seen = lock(&self.seen);
        let first = seen.1.insert(top.to_path_buf());
        let mut branches = Vec::new();
        for entry in entries.iter().filter(|e| e.status == MergeStatus::Merged) {
            if seen.0.insert(entry.id.to_string()) && !first && !branches.contains(&entry.branch) {
                branches.push(entry.branch.clone());
            }
        }
        branches
    }
}

/// The queue of the repo at `top` holds `entries`: delete the checkpoint
/// refs of the branches that landed since it was last looked at, on a
/// task of its own.
pub(crate) fn landed(hub: &AgentHub, top: &Path, entries: &[MergeEntry]) {
    let branches = hub
        .coordinated
        .checkpoints
        .landings
        .new_landings(top, entries);
    if branches.is_empty() {
        return;
    }
    let top = top.to_path_buf();
    tokio::spawn(async move {
        for branch in branches {
            match delete_refs(&top, Which::Branch(&branch)).await {
                Ok(deleted) if !deleted.is_empty() => {
                    tracing::info!(%branch, refs = ?deleted, "Deleted the checkpoints of a landed branch");
                }
                Ok(_) => {}
                Err(failed) => {
                    tracing::warn!(%branch, error = %failed.message, "Could not delete a landed branch's checkpoints");
                }
            }
        }
    });
}

/// Delete the checkpoint refs of members archived longer than their
/// project's `keep_days`.
pub(crate) async fn sweep_archived(hub: &AgentHub) {
    let now = chrono::Utc::now();
    let archived: Vec<(
        AgentId,
        Option<chrono::DateTime<chrono::Utc>>,
        Option<PathBuf>,
    )> = {
        let registry = lock(&hub.registry);
        registry
            .agents()
            .iter()
            .filter(|agent| agent.archived && !agent.removed)
            .map(|agent| {
                let id = agent.agent_id();
                let folder = registry.project_of(id).map(|p| p.folder.clone());
                (id, agent.archived_at, folder)
            })
            .collect()
    };
    for (member, at, folder) in archived {
        // An archive time is needed: without one nothing says the window
        // ever started.
        let (Some(at), Some(folder)) = (at, folder) else {
            continue;
        };
        if !super::config::past_window(Some(at), config_of(hub, member).keep_days, now) {
            continue;
        }
        let hex = member.to_hex();
        match delete_refs(&folder, Which::Member(&hex)).await {
            Ok(deleted) if !deleted.is_empty() => {
                tracing::info!(member = %hex, refs = ?deleted, "Deleted an archived member's checkpoints past its window");
            }
            Ok(_) => {}
            Err(failed) => {
                tracing::debug!(member = %hex, error = %failed.message, "Could not sweep an archived member's checkpoints");
            }
        }
    }
}
