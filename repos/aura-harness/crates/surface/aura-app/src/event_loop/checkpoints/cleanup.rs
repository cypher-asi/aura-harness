//! Delete checkpoints proven covered by a new landing. Leave other refs
//! for the archive sweep after the member's recovery window expires.

use super::config_of;
use crate::event_loop::subagents::{lock, AgentHub};
use aura_core_types::AgentId;
use aura_exec_merge_queue::{EntryId, MergeEntry, MergeStatus};
use aura_exec_tools::git_tool::checkpoint::{delete_refs, Which};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Entry ids are unique within a repo's queue, not across repos.
#[derive(Default)]
pub(crate) struct Landings {
    seen: Mutex<HashMap<PathBuf, HashSet<EntryId>>>,
}

impl Landings {
    /// A repo's first look records history without triggering cleanup.
    pub(crate) fn new_landings(
        &self,
        common: &Path,
        entries: &[MergeEntry],
    ) -> Vec<(String, String)> {
        let mut repos = lock(&self.seen);
        let first = !repos.contains_key(common);
        let seen = repos.entry(common.to_path_buf()).or_default();
        entries
            .iter()
            .filter(|entry| entry.status == MergeStatus::Merged)
            .filter(|entry| seen.insert(entry.id.clone()) && !first)
            .map(|entry| (entry.branch.clone(), entry.head.clone()))
            .collect()
    }
}

/// Run the coverage check and conditional deletion off the event loop.
pub(crate) fn landed(hub: &AgentHub, common: &Path, top: &Path, entries: &[MergeEntry]) {
    let landings = hub
        .coordinated
        .checkpoints
        .landings
        .new_landings(common, entries);
    if landings.is_empty() {
        return;
    }
    let top = top.to_path_buf();
    tokio::spawn(async move {
        for (branch, head) in landings {
            let which = Which::Landed {
                branch: &branch,
                head: &head,
            };
            match delete_refs(&top, which).await {
                Ok(deleted) if !deleted.is_empty() => {
                    tracing::info!(%branch, %head, refs = ?deleted, "Deleted checkpoints covered by the landed head");
                }
                Ok(_) => {}
                Err(failed) => {
                    tracing::warn!(%branch, %head, error = %failed.message, "Could not clean up landed checkpoints");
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
