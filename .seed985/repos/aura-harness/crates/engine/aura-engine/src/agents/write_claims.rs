//! Which subagents that change files hold which part of each workspace.
//!
//! A subagent that edits claims its workspace whole, or only the paths
//! it says it changes ([`Scope`]). Claims that share no path are held
//! side by side; a whole claim shares every path. A claim waits while one
//! held there, or one queued there before it, shares a path with it, so a
//! whole claim is not starved by a stream of narrow ones. Every release
//! wakes the claims waiting in that workspace to look again.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aura_core_types::AgentId;
use aura_exec_tools::todo::paths_overlap;
use parking_lot::Mutex;
use tokio::sync::watch;

/// What part of its workspace a subagent claims.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// All of it
    Whole,
    /// These files or folders, relative to the workspace; a glob stands
    /// for the folder before its first wildcard
    Paths(Vec<String>),
}

impl Scope {
    /// The paths `paths` lists, or the whole workspace when it lists none.
    #[must_use]
    pub fn of(paths: &[String]) -> Self {
        let listed: Vec<String> = paths
            .iter()
            .map(|path| path.trim())
            .filter(|path| !path.is_empty())
            .map(str::to_string)
            .collect();
        if listed.is_empty() {
            Self::Whole
        } else {
            Self::Paths(listed)
        }
    }

    /// Whether `self` and `other` name some of the same files.
    #[must_use]
    pub fn shares(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Paths(ours), Self::Paths(theirs)) => ours
                .iter()
                .any(|a| theirs.iter().any(|b| paths_overlap(a, b))),
            _ => true,
        }
    }

    /// The files of `files` (absolute, or relative to `workspace`) it
    /// doesn't name, relative to `workspace`; none for a whole claim.
    #[must_use]
    pub fn outside(&self, files: &[String], workspace: &Path) -> Vec<String> {
        let Self::Paths(paths) = self else {
            return Vec::new();
        };
        files
            .iter()
            .map(|file| relative(file, workspace))
            .filter(|file| !paths.iter().any(|path| paths_overlap(path, file)))
            .collect()
    }
}

/// `file` relative to `workspace` when it lies inside it.
fn relative(file: &str, workspace: &Path) -> String {
    Path::new(file)
        .strip_prefix(workspace)
        .map_or_else(|_| file.to_string(), |rest| rest.display().to_string())
}

/// One claim, held or waiting.
struct Entry {
    id: u64,
    /// The agent that claims it
    agent: AgentId,
    /// Its name, for the claims that wait on it
    holder: String,
    scope: Scope,
    held: bool,
}

/// The claims on one workspace, oldest first, and what tells its waiting
/// claims to look again.
struct Workspace {
    entries: Vec<Entry>,
    released: watch::Sender<u64>,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            released: watch::channel(0).0,
        }
    }
}

#[derive(Default)]
struct Claims {
    workspaces: HashMap<PathBuf, Workspace>,
    last_id: u64,
}

/// The claims on every workspace. Clones share them.
#[derive(Clone, Default)]
pub struct WriteClaims {
    claims: Arc<Mutex<Claims>>,
}

impl WriteClaims {
    /// Queue a claim by `agent`, named `holder`, on `scope` of
    /// `workspace`; it holds nothing until [`Claim::take`] succeeds.
    #[must_use]
    pub fn queue(&self, workspace: PathBuf, agent: AgentId, holder: &str, scope: Scope) -> Claim {
        let mut claims = self.claims.lock();
        claims.last_id += 1;
        let id = claims.last_id;
        claims
            .workspaces
            .entry(workspace.clone())
            .or_default()
            .entries
            .push(Entry {
                id,
                agent,
                holder: holder.to_string(),
                scope: scope.clone(),
                held: false,
            });
        Claim {
            claims: self.clone(),
            workspace,
            id,
            scope,
        }
    }

    /// Whether one of `agents` holds a claim anywhere.
    #[must_use]
    pub fn held_by_any(&self, agents: &[AgentId]) -> bool {
        self.claims.lock().workspaces.values().any(|workspace| {
            workspace
                .entries
                .iter()
                .any(|entry| entry.held && agents.contains(&entry.agent))
        })
    }
}

/// Why a claim can't be held yet.
pub struct Busy {
    /// Who holds, or waits ahead with, a claim sharing its paths
    pub holder: String,
    /// Whether either claim is on the whole workspace
    pub whole: bool,
    /// Changes when a claim in the workspace is released
    pub released: watch::Receiver<u64>,
}

/// A claim on part of a workspace, queued by [`WriteClaims::queue`] and
/// held once [`Self::take`] succeeds. Dropping it releases it.
pub struct Claim {
    claims: WriteClaims,
    workspace: PathBuf,
    id: u64,
    scope: Scope,
}

impl Claim {
    #[must_use]
    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    /// Hold the claim, unless a claim held in its workspace, or queued
    /// there before it, shares a path with it.
    ///
    /// # Errors
    /// [`Busy`], naming the claim it waits on, while one does.
    pub fn take(&self) -> Result<(), Busy> {
        let mut claims = self.claims.claims.lock();
        let Some(workspace) = claims.workspaces.get_mut(&self.workspace) else {
            return Ok(());
        };
        let blocker = workspace.entries.iter().find(|entry| {
            entry.id != self.id
                && (entry.held || entry.id < self.id)
                && entry.scope.shares(&self.scope)
        });
        if let Some(blocker) = blocker {
            return Err(Busy {
                holder: blocker.holder.clone(),
                whole: blocker.scope == Scope::Whole || self.scope == Scope::Whole,
                released: workspace.released.subscribe(),
            });
        }
        if let Some(entry) = workspace.entries.iter_mut().find(|e| e.id == self.id) {
            entry.held = true;
        }
        Ok(())
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut claims = self.claims.claims.lock();
        if let Some(workspace) = claims.workspaces.get_mut(&self.workspace) {
            workspace.entries.retain(|entry| entry.id != self.id);
            workspace.released.send_modify(|n| *n = n.wrapping_add(1));
            if workspace.entries.is_empty() {
                claims.workspaces.remove(&self.workspace);
            }
        }
    }
}

#[cfg(test)]
mod tests;
