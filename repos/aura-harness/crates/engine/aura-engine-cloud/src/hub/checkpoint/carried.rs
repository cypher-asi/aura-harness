//! A managed member's checkpoint, read off its machine and saved by the
//! hub.
//!
//! A managed machine's workspace is seeded from a bundle: it has no
//! `origin` and holds no credential, so nothing there can push a
//! checkpoint. The node's own save
//! ([`WorkRequest::Checkpoint`](crate::work_recovery::WorkRequest)) hands
//! its commit to a broker on the machine's host that pushes it, and no
//! machine has that broker: every save through it was refused. So the
//! hub carries the checkpoint as it carries a ship. It reads where the
//! workspace is ([`position`]), has the node write the working tree as a
//! git tree (the patch route, which every pull uses), brings the objects
//! the project lacks into it (the branch as a bundle where the node has
//! that route, the rest from the machine's object files) and saves them
//! with the user's own git credentials
//! ([`checkpoint_carried`]). Every route used is one a node from before
//! all of this has, so a machine needs nothing new.
//!
//! ## Invariants
//!
//! - Nothing is run or changed on the machine but what a pull does: the
//!   node writes the tree's objects beside the workspace's own.
//! - No branch, index or working tree file of the project changes: the
//!   work is kept at [`CARRIED_REFS`](delta::CARRIED_REFS)`/<member>`
//!   until its checkpoint is confirmed, then only at the checkpoint's
//!   ref.
//! - A checkpoint is whole or says what it lacks: files the read left on
//!   the machine and `.env` files the tree never holds are in `skipped`.
//! - A save that failed before the project held the work reports no
//!   lists, so it reads as "what it holds couldn't be read", never as a
//!   workspace with nothing in it.
//! - Only the placement's own authenticated claim is used, and a machine
//!   is never woken or asked twice on another path.
//!
//! ## Failure modes
//!
//! A node from before the bundle route gives its commits only as object
//! files, and git packs those after several thousand: the save then
//! fails saying so, and the member ships instead. A node that names no
//! tree for its working tree (older still) can't be checkpointed.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use aura_core_types::time::now_ms;
use aura_core_types::AgentId;
use aura_exec_merge_queue::RepoPaths;
use aura_exec_tools::git_tool::checkpoint::{
    checkpoint_carried, Carried, CheckpointRequest, FailKind, Failed,
};
use parking_lot::Mutex;

use super::position::{read_position, Position};
use super::{CheckpointResult, CloudHub};
use crate::delta::{self, loose::CARRIER_REF};
use crate::hub::node_client::NodeClient;
use crate::hub::pull::{blocking, read_work};
use crate::work_recovery::{WorkReply, WorkRequest};
use crate::{CloudError, CloudResult};

/// Longest the machine is asked which files it has changed.
const INSPECT_LIMIT: Duration = Duration::from_secs(30);
/// Times the workspace is read again when its branch moved meanwhile.
const MOVED_TRIES: usize = 2;

/// One save of a member at a time: two would share the ref its work is
/// carried at.
#[derive(Default)]
pub(super) struct Carrying(Mutex<HashMap<AgentId, Arc<tokio::sync::Mutex<()>>>>);

impl Carrying {
    fn gate(&self, agent: AgentId) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(self.0.lock().entry(agent).or_default())
    }
}

/// A workspace as it was read: where it is and its working tree.
pub(super) struct Work {
    pub(super) at: Position,
    pub(super) tree: String,
}

/// A read that failed before the project held the work.
fn unread(err: &CloudError) -> Failed {
    Failed::new(
        FailKind::Other,
        format!("its machine's work couldn't be read: {err}"),
    )
}

/// Where the workspace is and its working tree as the node writes it,
/// read again while the branch moves between the two.
pub(super) async fn workspace_now(node: &NodeClient) -> CloudResult<Work> {
    let mut at = read_position(node).await?;
    let mut tries = 0;
    loop {
        let tree = node.patch().await?.tree.ok_or_else(|| CloudError::Node {
            node: node.node().to_string(),
            op: "read the working tree",
            message: "its node is from before a patch named its tree; place the member on a new \
                      machine"
                .to_string(),
        })?;
        let after = read_position(node).await?;
        tries += 1;
        // A commit made meanwhile is in the tree either way: after the
        // last try the newest tip is saved with the tree read before it.
        if after == at || tries == MOVED_TRIES {
            return Ok(Work { at: after, tree });
        }
        at = after;
    }
}

/// The path of a `git status --porcelain` line when the working tree
/// holds a `.env` file the index doesn't: one the node's tree leaves out.
fn env_file_left_out(line: &str) -> Option<String> {
    let (status, path) = (line.get(..2)?, line.get(3..)?);
    if status.ends_with(' ') {
        return None;
    }
    let path = path.rsplit(" -> ").next()?.trim_matches('"');
    let name = path.rsplit('/').next()?;
    (name == ".env" || name.starts_with(".env.")).then(|| path.to_string())
}

impl CloudHub {
    /// Checkpoint managed `agent`'s work on `machine` within `timeout`:
    /// read it off the machine into the project and save it from there,
    /// its uncommitted files cut at `max_mb`.
    pub(super) async fn carry_checkpoint(
        &self,
        agent: AgentId,
        machine: &str,
        max_mb: u64,
        timeout: Duration,
    ) -> CheckpointResult {
        let carried = async {
            let gate = self.sleep_checkpoints.carrying.gate(agent);
            let _one_at_a_time = gate.lock().await;
            self.carry(agent, machine, max_mb).await
        };
        match tokio::time::timeout(timeout, carried).await {
            Ok(result) => result,
            Err(_) => Err(Failed::new(
                FailKind::Network,
                format!(
                    "its machine's work wasn't read and saved in {}s",
                    timeout.as_secs()
                ),
            )),
        }
    }

    async fn carry(&self, agent: AgentId, machine: &str, max_mb: u64) -> CheckpointResult {
        let hex = agent.to_hex();
        let node = self.checkpoint_node(&hex, machine).await?;
        let project = self.placements.lock().agents.get(&hex).cloned();
        let project = project
            .map(|placed| placed.project_dir)
            .ok_or_else(|| Failed::new(FailKind::Other, "it has no cloud machine"))?;
        let max_bytes = max_mb.saturating_mul(1024 * 1024);
        let work = workspace_now(&node).await.map_err(|err| unread(&err))?;
        let (tree, mut left_out) = self
            .bring(&hex, &node, &project, &work, max_bytes)
            .await
            .map_err(|err| unread(&err))?;
        left_out.extend(self.env_files_left_out(&hex, machine).await);
        let top = RepoPaths::of(&project)
            .await
            .map_err(|err| Failed::new(FailKind::NotARepo, err.to_string()))?
            .top;
        let request = CheckpointRequest {
            max_bytes,
            ..CheckpointRequest::new(hex.clone())
        };
        let carried = Carried {
            branch: work.at.branch,
            head: work.at.head,
            tree,
            left_out,
        };
        let saved = checkpoint_carried(&top, &request, &carried).await?;
        // The checkpoint's own ref holds the work from here on.
        let dropped = blocking("forget the carried work", move || {
            delta::drop_carried(&project, &hex)
        });
        if let Ok(Err(err)) | Err(err) = dropped.await {
            tracing::debug!(%agent, error = %err, "could not forget a member's carried work; the next save replaces it");
        }
        Ok(saved)
    }

    /// Bring what `work` reaches that `project` lacks into it. Returns
    /// the tree to checkpoint, and the files of the working tree it does
    /// not hold.
    async fn bring(
        &self,
        hex: &str,
        node: &NodeClient,
        project: &Path,
        work: &Work,
        max_bytes: u64,
    ) -> CloudResult<(String, Vec<String>)> {
        let (head, tree) = (work.at.head.clone(), work.tree.clone());
        self.bring_bundled(hex, node, project, &work.at).await;
        let read = read_work(node, project, (&head, &tree), max_bytes).await?;
        if read.objects == 0 && read.left_out.is_empty() {
            return Ok((tree, Vec::new()));
        }
        let (project, member) = (project.to_path_buf(), hex.to_string());
        blocking("take the machine's work", move || {
            let (tree, left_out) = read.scratch.without(&tree, &read.left_out)?;
            read.scratch.carry(&head, &tree)?;
            delta::fetch_carried(&project, read.scratch.path(), CARRIER_REF, &member)?;
            Ok((tree, left_out))
        })
        .await?
    }

    /// Take the branch of `at` from the node as a bundle when it is one
    /// the node bundles and the project lacks its tip. Best effort: what
    /// it does not bring is read from the machine's object files.
    async fn bring_bundled(&self, hex: &str, node: &NodeClient, project: &Path, at: &Position) {
        let (at_project, head) = (project.to_path_buf(), at.head.clone());
        let has_tip = blocking("look for the branch tip", move || {
            delta::has_commit(&at_project, &head)
        });
        if !at.branch.starts_with("aura/") || has_tip.await.unwrap_or(false) {
            return;
        }
        let bundle = match node.branch_bundle(&at.branch).await {
            Ok(Some(bundle)) => bundle,
            Ok(None) => return,
            Err(err) => {
                tracing::debug!(agent = %hex, branch = %at.branch, error = %err, "no bundle of the branch; reading its object files");
                return;
            }
        };
        if let Err(err) = self
            .keep_bundle(hex, project, &at.branch, bundle.bytes)
            .await
        {
            tracing::debug!(agent = %hex, branch = %at.branch, error = %err, "the branch's bundle was no use; reading its object files");
        }
    }

    /// Fetch `branch` from the bundle `bytes` into the project, under the
    /// ref `hex`'s work is carried at.
    async fn keep_bundle(
        &self,
        hex: &str,
        project: &Path,
        branch: &str,
        bytes: Vec<u8>,
    ) -> CloudResult<()> {
        let save = |err| CloudError::io("save the workspace's branch", err);
        let dir = self.home.join(hex);
        tokio::fs::create_dir_all(&dir).await.map_err(save)?;
        let path = dir.join(format!("carried-{}.bundle", now_ms()));
        tokio::fs::write(&path, bytes).await.map_err(save)?;
        let (project, file) = (project.to_path_buf(), path.clone());
        let (source, member) = (format!("refs/heads/{branch}"), hex.to_string());
        let fetched = blocking("fetch the workspace's branch", move || {
            delta::fetch_carried(&project, &file, &source, &member)
        })
        .await;
        let _ = tokio::fs::remove_file(&path).await;
        fetched?
    }

    /// The `.env` files `hex`'s workspace has changed, which the tree the
    /// node writes never holds. None when the machine can't say: a node
    /// from before the question.
    async fn env_files_left_out(&self, hex: &str, machine: &str) -> Vec<String> {
        let ask = WorkRequest::Inspect {
            member: hex.to_string(),
        };
        match self
            .managed_work_request(hex, machine, ask, INSPECT_LIMIT)
            .await
        {
            Ok(WorkReply::Inspection { uncommitted, .. }) => uncommitted
                .iter()
                .filter_map(|line| env_file_left_out(line))
                .collect(),
            Ok(WorkReply::Recovery { .. }) => Vec::new(),
            Err(why) => {
                tracing::debug!(agent = %hex, error = %why.message, "the machine did not list its changed files; .env files are not checked");
                Vec::new()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::env_file_left_out;

    #[test]
    fn only_env_files_the_working_tree_changed_are_left_out() {
        let left = |line: &str| env_file_left_out(line);
        assert_eq!(left("?? .env").as_deref(), Some(".env"));
        assert_eq!(left(" M web/.env.local").as_deref(), Some("web/.env.local"));
        assert_eq!(left("MM .env.example").as_deref(), Some(".env.example"));
        assert_eq!(
            left("RM old -> \"deploy/.env\"").as_deref(),
            Some("deploy/.env")
        );
        // Staged as it is: the tree holds the index's copy.
        assert_eq!(left("M  .env.example"), None);
        assert_eq!(left("A  .env"), None);
        for other in [" M src/env.rs", "?? .envrc", "?? notes.md", "", "??"] {
            assert_eq!(left(other), None, "{other:?}");
        }
    }
}
