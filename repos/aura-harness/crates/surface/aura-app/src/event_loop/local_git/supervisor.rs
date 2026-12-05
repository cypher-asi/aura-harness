//! Keeping one local git worker per repo of the local channels: started
//! when a local coordinator's channel has a project in a repo with an
//! `origin`, started again when its task ended (it died), stopped when no
//! local channel is left on its repo.

use super::reports::Report;
use super::worker::{Shared, WorkerHandle};
use super::{LocalChannel, LocalGitDesk};
use crate::local_git::git;
use crate::local_git::observe::{Repo, REMOTE};
use crate::local_git::SyncState;
use aura_core_types::AgentId;
use aura_exec_merge_queue::RepoPaths;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

/// The local channels on one repo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RepoGroup {
    pub(crate) repo: Repo,
    /// `(channel id, coordinator)`
    pub(crate) channels: Vec<(String, AgentId)>,
}

/// What the local channels need: a worker per repo, keyed by its common
/// git dir, why the coordinators left out have none, and the member
/// branches of live agents that the workers' sweeps leave.
#[derive(Debug, Default)]
pub(crate) struct Wanted {
    pub(crate) groups: HashMap<PathBuf, RepoGroup>,
    pub(crate) why_not: HashMap<AgentId, String>,
    pub(crate) keep: HashSet<String>,
}

/// Group `channels` by repo, leaving out (with why) those whose project
/// is in no repo or one without an `origin`.
pub(crate) async fn resolve(
    channels: Vec<LocalChannel>,
    why_not: HashMap<AgentId, String>,
) -> Wanted {
    let mut wanted = Wanted {
        why_not,
        ..Wanted::default()
    };
    for channel in channels {
        let Ok(paths) = RepoPaths::of(&channel.folder).await else {
            let why = format!(
                "its project folder {} is in no git repository",
                channel.folder.display()
            );
            wanted.why_not.insert(channel.coordinator, why);
            continue;
        };
        if git::ok(&paths.top, &["remote", "get-url", REMOTE])
            .await
            .is_err()
        {
            let why = format!(
                "the repository at {} has no `{REMOTE}` remote",
                paths.top.display()
            );
            wanted.why_not.insert(channel.coordinator, why);
            continue;
        }
        let entry = channel_entry(&channel);
        match wanted.groups.get_mut(&paths.common) {
            Some(group) => group.channels.push(entry),
            None => {
                // A repo without `origin/HEAD` learns origin's default
                // branch first, so a `master` repo follows `master`.
                aura_exec_merge_queue::learn_remote_default(&paths.top).await;
                let target = aura_exec_merge_queue::resolve_target(&paths.top).await;
                let repo = Repo {
                    top: paths.top.clone(),
                    target,
                };
                let group = RepoGroup {
                    repo,
                    channels: vec![entry],
                };
                wanted.groups.insert(paths.common.clone(), group);
            }
        }
    }
    wanted
}

fn channel_entry(channel: &LocalChannel) -> (String, AgentId) {
    (channel.channel_id.clone(), channel.coordinator)
}

impl LocalGitDesk {
    /// Make the workers what `wanted` says, reporting through `reporter`
    /// and stopping with `quit`: start the missing ones and those whose
    /// task ended, carrying on their state, and stop those no channel
    /// needs any more.
    pub(crate) fn apply(
        &self,
        wanted: Wanted,
        reporter: &Arc<dyn Report>,
        quit: &CancellationToken,
    ) {
        let mut inner = crate::event_loop::subagents::lock(&self.inner);
        let gone: Vec<PathBuf> = inner
            .workers
            .keys()
            .filter(|common| !wanted.groups.contains_key(*common))
            .cloned()
            .collect();
        for common in gone {
            if let Some(worker) = inner.workers.remove(&common) {
                info!(top = %worker.repo.top.display(), "No local channel is left on a repo; its local git worker stops");
                worker.stop();
            }
        }
        inner.of_coordinator.clear();
        for (common, group) in wanted.groups {
            for (_, coordinator) in &group.channels {
                inner.of_coordinator.insert(*coordinator, common.clone());
            }
            let kept = inner.workers.remove(&common);
            let worker = keep_or_start(kept, group, &wanted.keep, reporter, quit);
            inner.workers.insert(common, worker);
        }
        inner.why_not = wanted.why_not;
    }

    /// The live members changed (one was archived): give every worker
    /// `keep`, the member branches of live agents, and wake it, so the
    /// branches no member owns any more are swept soon.
    pub(crate) fn members_changed(&self, keep: &HashSet<String>) {
        let inner = crate::event_loop::subagents::lock(&self.inner);
        for worker in inner.workers.values() {
            *crate::event_loop::subagents::lock(&worker.shared.keep) = Some(keep.clone());
            worker.wake();
        }
    }
}

/// `kept`, the worker of `group`'s repo, when it still runs on the same
/// repo and target (its channels updated), else a new one carrying on
/// its state.
fn keep_or_start(
    kept: Option<WorkerHandle>,
    group: RepoGroup,
    keep: &HashSet<String>,
    reporter: &Arc<dyn Report>,
    quit: &CancellationToken,
) -> WorkerHandle {
    let shared = match kept {
        Some(worker) if !worker.is_finished() && worker.repo == group.repo => {
            *crate::event_loop::subagents::lock(&worker.shared.channels) = group.channels;
            *crate::event_loop::subagents::lock(&worker.shared.keep) = Some(keep.clone());
            return worker;
        }
        Some(worker) => {
            if worker.is_finished() {
                warn!(top = %worker.repo.top.display(), "A local git worker ended; starting it again");
            }
            worker.stop();
            *crate::event_loop::subagents::lock(&worker.shared.channels) = group.channels;
            *crate::event_loop::subagents::lock(&worker.shared.keep) = Some(keep.clone());
            worker.shared
        }
        None => {
            let starting = SyncState::starting(&group.repo.target, group.repo.top.clone());
            Arc::new(Shared {
                state: tokio::sync::watch::Sender::new(starting),
                channels: Mutex::new(group.channels),
                keep: Mutex::new(Some(keep.clone())),
            })
        }
    };
    WorkerHandle::spawn(group.repo, shared, Arc::clone(reporter), quit.child_token())
}
