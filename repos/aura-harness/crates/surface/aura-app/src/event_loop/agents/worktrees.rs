//! Member worktrees following their agents into and out of the archive
//! ([`crate::isolation::member`]), and repaired before a session works
//! in one that lost its `.git` ([`session_folder`]).

use crate::agent_registry::AgentRegistry;
use crate::event_loop::subagents::{lock, AgentHub};
use crate::isolation::member::{
    is_member_worktree, member_branch, member_worktree_root, provision_member_worktree,
    remove_member_worktree, Removal,
};
use aura_core_types::AgentId;
use std::path::PathBuf;
use tracing::{info, warn};

/// The member worktree each of `agents` works in, if any: its own
/// folder, under the data dir's worktrees.
fn worktrees_of(hub: &AgentHub, agents: &[AgentId]) -> Vec<(AgentId, PathBuf)> {
    let registry = lock(&hub.registry);
    let data_dir = registry.data_dir().to_path_buf();
    agents
        .iter()
        .filter_map(|&agent| {
            let folder = registry.find(agent)?.folder.clone()?;
            is_member_worktree(&data_dir, &folder)
                .then(|| (agent, member_worktree_root(&data_dir, &folder)))
        })
        .collect()
}

/// At startup and once a day: remove the worktrees archived and removed
/// agents left once their project's recovery window (`keep_days` of
/// `.aura/checkpoints.toml`, R5.1) is over, when they hold no
/// uncommitted work, as [`remove`] does. Until then a worktree stays for
/// `recover_work`. An agent with no archive time is past its window.
pub(crate) async fn release_archived(hub: &AgentHub) {
    let now = chrono::Utc::now();
    let gone: Vec<(AgentId, Option<chrono::DateTime<chrono::Utc>>)> = lock(&hub.registry)
        .agents()
        .iter()
        .filter(|agent| agent.archived || agent.removed)
        .map(|agent| (agent.agent_id(), agent.archived_at))
        .collect();
    let expired: Vec<AgentId> = gone
        .into_iter()
        .filter(|(agent, at)| {
            let keep = crate::event_loop::checkpoints::config_of(hub, *agent).keep_days;
            let keep = chrono::Duration::days(i64::try_from(keep).unwrap_or(36_500));
            at.is_none_or(|at| now.signed_duration_since(at) >= keep)
        })
        .map(|(agent, _)| agent)
        .collect();
    let left: Vec<AgentId> = kept_worktrees(hub, &expired)
        .into_iter()
        .map(|(agent, _)| agent)
        .collect();
    if left.is_empty() {
        return;
    }
    info!(
        count = left.len(),
        "Letting go of the worktrees archived agents left, past their recovery window"
    );
    remove(hub, &left).await;
}

/// The worktrees of `agents` still on disk: archived ones' are kept for
/// their recovery window ([`release_archived`] removes them after).
pub(crate) fn kept_worktrees(hub: &AgentHub, agents: &[AgentId]) -> Vec<(AgentId, PathBuf)> {
    worktrees_of(hub, agents)
        .into_iter()
        .filter(|(_, worktree)| worktree.join(".git").exists())
        .collect()
}

/// Remove `agents`' worktrees that hold no uncommitted work (logged when
/// one is kept). Their branches stay; the local git workers' sweeps
/// delete those that hold no work of their own.
async fn remove(hub: &AgentHub, agents: &[AgentId]) {
    let found = worktrees_of(hub, agents);
    if found.is_empty() {
        return;
    }
    // A join error means the blocking pool is gone: the app is closing.
    let _ = tokio::task::spawn_blocking(move || {
        for (agent, worktree) in found {
            match remove_member_worktree(&worktree) {
                Ok(Removal::Kept) => info!(
                    %agent,
                    worktree = %worktree.display(),
                    "Kept an archived member's worktree: it holds uncommitted work"
                ),
                Ok(_) => {}
                Err(err) => {
                    warn!(%agent, error = %err, "Could not remove an archived member's worktree");
                }
            }
        }
    })
    .await;
}

/// `agents` were restored: add back the worktrees archiving removed (or
/// that lost their `.git` since), on their branches, from their
/// project's folder.
pub(super) async fn restore(hub: &AgentHub, agents: &[AgentId]) {
    let wanted: Vec<(AgentId, Repair)> = {
        let found = worktrees_of(hub, agents);
        let registry = lock(&hub.registry);
        found
            .into_iter()
            .filter(|(_, worktree)| !worktree.join(".git").exists())
            .filter_map(|(agent, worktree)| Some((agent, repair_of(&registry, agent, worktree)?)))
            .collect()
    };
    if wanted.is_empty() {
        return;
    }
    // A join error means the blocking pool is gone: the app is closing.
    let _ = tokio::task::spawn_blocking(move || {
        for (agent, repair) in wanted {
            if let Err(err) = repair.run() {
                warn!(%agent, error = %err, "Could not add back a restored member's worktree");
            }
        }
    })
    .await;
}

/// The folder `agent`'s session works in: the one it works in now
/// ([`AgentRegistry::project_folder`]). When that is a member worktree
/// that lost its `.git` (archived, then re-created empty; a remove that
/// failed halfway), it is made a worktree again first, on its owner's
/// branch: a session never runs in a member folder git would resolve to
/// the checkout around it. `Ok(None)` when it has no folder.
///
/// The registry is read and let go before git runs; a worktree in order
/// costs one `exists()`.
///
/// # Errors
/// The worktree couldn't be made again; what to tell the user.
pub(crate) fn session_folder(hub: &AgentHub, agent: AgentId) -> Result<Option<PathBuf>, String> {
    let (folder, repair) = {
        let registry = lock(&hub.registry);
        let Some(folder) = registry.project_folder(agent) else {
            return Ok(None);
        };
        let data_dir = registry.data_dir();
        if !is_member_worktree(data_dir, &folder) {
            return Ok(Some(folder));
        }
        let worktree = member_worktree_root(data_dir, &folder);
        if worktree.join(".git").exists() {
            return Ok(Some(folder));
        }
        let repair = repair_of(&registry, agent, worktree.clone());
        (folder, repair.ok_or(worktree))
    };
    let repair = repair.map_err(|worktree| {
        format!(
            "{} lost its .git and its project's folder is unknown, so it can't be made a \
             worktree again",
            worktree.display()
        )
    })?;
    match repair.run() {
        Ok(Some(_)) => {
            info!(%agent, worktree = %repair.worktree.display(), "Made a member's worktree again: it had lost its .git");
            Ok(Some(folder))
        }
        Ok(None) => Err(format!(
            "{} lost its .git, and its project's folder {} is in no git repository to make it \
             again from",
            repair.worktree.display(),
            repair.shared.display()
        )),
        Err(err) => Err(format!(
            "{} lost its .git and could not be made a worktree again: {err}",
            repair.worktree.display()
        )),
    }
}

/// How to make a member worktree again.
struct Repair {
    /// The project folder it is a worktree of
    shared: PathBuf,
    /// The worktree
    worktree: PathBuf,
    /// Its owner's branch
    branch: String,
}

impl Repair {
    fn run(&self) -> Result<Option<PathBuf>, crate::isolation::IsolationError> {
        provision_member_worktree(&self.shared, &self.worktree, &self.branch)
    }
}

/// How to make `worktree`, which `agent` works in, again: from its
/// owner's project folder, on its owner's branch. The owner is the agent
/// the worktree is named after (a subagent works in its member's), else
/// `agent`. `None` when neither has a project.
fn repair_of(registry: &AgentRegistry, agent: AgentId, worktree: PathBuf) -> Option<Repair> {
    let owner = worktree
        .file_name()
        .and_then(|name| AgentId::from_hex(&name.to_string_lossy()).ok())
        .filter(|owner| registry.find(*owner).is_some())
        .unwrap_or(agent);
    let shared = registry
        .project_of(owner)
        .or_else(|| registry.project_of(agent))?
        .folder
        .clone();
    let definition = registry.find(owner)?.definition.clone();
    let branch = member_branch(definition.as_deref(), &owner.to_hex());
    Some(Repair {
        shared,
        worktree,
        branch,
    })
}
