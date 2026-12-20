//! A checkpoint of work that is not in a working tree here: a commit and
//! a tree brought into the repository from somewhere else.
//!
//! A managed cloud machine's workspace has no `origin` and holds no
//! credential, so it can't push its own checkpoint. Its hub, the app on
//! the user's computer, reads the workspace's branch tip and its working
//! tree (as a git tree) off the machine into the project and saves them
//! from there with [`checkpoint_carried`]. The checkpoint is the same
//! commit a workspace would have pushed itself, so [`super::restore`]
//! brings it back like any other.
//!
//! ## Invariants
//!
//! - Nothing of the repository's own changes: not its `HEAD`, a branch,
//!   its index or a working tree file. Only `refs/aura/wip/*` is written,
//!   here and on `origin`.
//! - The carrier answers for what the tree holds. Files it could not
//!   bring ([`Carried::left_out`]) are in the checkpoint's `skipped`, so
//!   a checkpoint is never called whole while a file is missing.
//! - The size limit of a request is the carrier's to keep: what it read
//!   is already here, and nothing is measured again.

use std::path::Path;

use super::super::push::check_branch_name;
use super::super::GitToolError;
use super::snapshot::{paths_z, Head, Scratch, Tree};
use super::{
    git, git_env, git_ok, is_member_id, lines, remote, CheckpointRequest, FailKind, Failed, Saved,
    DETACHED, MAX_LIST, STEP,
};

/// A workspace's work, as objects of the repository it is saved from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carried {
    /// The branch the workspace is on ([`DETACHED`] for none)
    pub branch: String,
    /// That branch's tip: a commit of the repository
    pub head: String,
    /// The workspace's working tree: a tree of the repository
    pub tree: String,
    /// Files of the workspace the tree does not hold as they are there
    pub left_out: Vec<String>,
}

/// Save `carried` from `repo` as `request`'s member's checkpoint:
/// confirmed on `origin`, or why not with what it left unsaved.
///
/// # Errors
///
/// [`Failed`] when a name or id is refused, `repo` lacks the commit or
/// the tree, or the checkpoint could not be confirmed on the remote.
pub async fn checkpoint_carried(
    repo: &Path,
    request: &CheckpointRequest,
    carried: &Carried,
) -> Result<Saved, Failed> {
    carried.check(repo, &request.member).await?;
    let head = Head {
        branch: carried.branch.clone(),
        head: carried.head.clone(),
    };
    let unsaved = carried.unsaved_lists(repo).await.map_err(|error| {
        Failed::new(
            FailKind::Other,
            format!("could not read the carried work: {error}"),
        )
    })?;
    remote::save(repo, request, &head, unsaved, Some(carried)).await
}

/// Whether `id` is a full object id.
fn is_object_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Carried {
    /// Refuse a member, branch or id that may not reach a command line,
    /// and a commit or tree `repo` does not have.
    async fn check(&self, repo: &Path, member: &str) -> Result<(), Failed> {
        let refuse = |why: String| Err(Failed::new(FailKind::Other, why));
        if !is_member_id(member) {
            return refuse(format!("{member:?} is no member id"));
        }
        if self.branch != DETACHED && check_branch_name(&self.branch).is_err() {
            return refuse(format!("{:?} is no branch name", self.branch));
        }
        for (id, kind) in [(&self.head, "commit"), (&self.tree, "tree")] {
            if !is_object_id(id) {
                return refuse(format!("{id:?} is no {kind} id"));
            }
            let object = format!("{id}^{{{kind}}}");
            if git_ok(repo, "rev-parse", &["-q", "--verify", &object])
                .await
                .is_none()
            {
                return refuse(format!("the repository has no {kind} {id}"));
            }
        }
        Ok(())
    }

    /// What the work holds that no remote branch has: the tip's commits
    /// on no remote branch, and the files its tree changes from the tip,
    /// each as its status letter and path.
    async fn unsaved_lists(&self, repo: &Path) -> Result<(Vec<String>, Vec<String>), GitToolError> {
        let limit = MAX_LIST.to_string();
        let ahead = git(
            repo,
            "log",
            &[
                "--format=%h %s",
                "-n",
                &limit,
                &self.head,
                "--not",
                "--remotes",
            ],
        )
        .await?;
        let args = [
            "--name-status",
            "--no-renames",
            "-z",
            &self.head,
            &self.tree,
        ];
        let changed = git_env(repo, "diff", &args, &[], STEP).await?;
        let mut fields = changed.split('\0');
        let mut dirty = Vec::new();
        while let (Some(status), Some(path)) = (fields.next(), fields.next()) {
            if dirty.len() < MAX_LIST && !path.is_empty() {
                dirty.push(format!("{status}  {path}"));
            }
        }
        Ok((lines(&ahead), dirty))
    }

    /// The tree to checkpoint: the carried one, without those of `drop`
    /// it adds to the tip (the remote refused them). The files it adds
    /// stand in for a working tree's untracked ones.
    pub(super) async fn tree_without(
        &self,
        repo: &Path,
        drop: &[String],
    ) -> Result<Tree, GitToolError> {
        let args = [
            "--name-only",
            "--no-renames",
            "--diff-filter=A",
            "-z",
            &self.head,
            &self.tree,
        ];
        let added = paths_z(&git_env(repo, "diff", &args, &[], STEP).await?);
        let dropped: Vec<&String> = drop.iter().filter(|path| added.contains(path)).collect();
        let mut skipped = self.left_out.clone();
        let mut tree = self.tree.clone();
        if !dropped.is_empty() {
            tree = self.rewritten(repo, &dropped).await?;
            skipped.extend(dropped.into_iter().cloned());
        }
        Ok(Tree {
            tree,
            untracked: added,
            skipped,
        })
    }

    /// The carried tree without `dropped`, files it adds to the tip:
    /// written from a scratch index, never the repository's own.
    async fn rewritten(&self, repo: &Path, dropped: &[&String]) -> Result<String, GitToolError> {
        let scratch = Scratch::empty(repo).await?;
        let index = scratch.0.to_string_lossy().into_owned();
        let env = [("GIT_INDEX_FILE", index.as_str())];
        git_env(repo, "read-tree", &[&self.tree], &env, STEP).await?;
        // A file the tip lacks leaves the index when it is reset to the
        // tip; with paths given, a reset moves neither HEAD nor a file.
        let literal: Vec<String> = dropped
            .iter()
            .map(|path| format!(":(literal){path}"))
            .collect();
        let mut args = vec!["-q", self.head.as_str(), "--"];
        args.extend(literal.iter().map(String::as_str));
        git_env(repo, "reset", &args, &env, STEP).await?;
        let tree = git_env(repo, "write-tree", &[], &env, STEP).await?;
        Ok(tree.trim().to_string())
    }
}
