//! Pushing a checkpoint and confirming it on the remote (R1.1, R1.5).
//!
//! The push goes to `origin` as `<commit>:refs/aura/wip/<member>/<branch>`
//! without `--force`: each checkpoint's second parent is the previous one,
//! so the push is a fast-forward. When another machine moved the ref in
//! between, the push is refused; the ref is fetched and the checkpoint
//! made again on top of it. A network failure is retried after each wait
//! of the request's backoff; auth, size and other refusals fail at once.
//! A refusal by the forge's secret scanning is retried once without the
//! flagged untracked files. A checkpoint is confirmed only when
//! `ls-remote` shows the ref at the commit pushed; the local ref of the
//! same name then records it, so an unchanged workspace needs no network.
//!
//! The same run saves work that is not in a working tree here but was
//! brought into the repository as a commit and a tree ([`super::carried`]).

use std::path::Path;

use super::super::push::{
    stderr_looks_remote_exhausted, stderr_looks_transient, stderr_looks_unauthorized,
};
use super::super::GitToolError;
use super::carried::Carried;
use super::snapshot::{build_tree, commit, head_of, message, Head, Tree};
use super::{
    git, git_env, git_ok, is_member_id, scan, unsaved_lists, wip_ref, CheckpointRequest, FailKind,
    Failed, Saved, NETWORK,
};

/// Times a push refused because the ref moved is made again.
const MAX_RACES: u32 = 3;

/// A checkpoint of `root`'s work for `request`: saved and confirmed on
/// `origin`, or why not with what it left unsaved.
///
/// # Errors
///
/// [`Failed`] when the checkpoint could not be confirmed on the remote.
pub async fn checkpoint(root: &Path, request: &CheckpointRequest) -> Result<Saved, Failed> {
    if !is_member_id(&request.member) {
        return Err(Failed::new(
            FailKind::Other,
            format!("{:?} is no member id", request.member),
        ));
    }
    let head = head_of(root).await?;
    let unsaved = unsaved_lists(root).await.map_err(|error| {
        Failed::new(
            FailKind::Other,
            format!("could not check workspace: {error}"),
        )
    })?;
    save(root, request, &head, unsaved, None).await
}

/// Push and confirm the checkpoint of `head` from `root`, whose unsaved
/// commits and files are `(ahead, dirty)`: of `root`'s working tree, or
/// of the tree `given` names.
pub(super) async fn save(
    root: &Path,
    request: &CheckpointRequest,
    head: &Head,
    (ahead, dirty): (Vec<String>, Vec<String>),
    given: Option<&Carried>,
) -> Result<Saved, Failed> {
    let unsaved = |failed: Failed| Failed {
        branch: Some(head.branch.clone()),
        head: Some(head.head.clone()),
        ahead: ahead.clone().into(),
        dirty: dirty.clone().into(),
        ..failed
    };
    if git_ok(root, "remote", &["get-url", "origin"])
        .await
        .is_none()
    {
        return Err(unsaved(Failed::new(
            FailKind::NoOrigin,
            "the workspace has no origin to save to",
        )));
    }
    let mut run = Run {
        root,
        request,
        refname: wip_ref(&request.member, &head.branch),
        head,
        given,
        drop: Vec::new(),
        attempts: 0,
    };
    match run.go().await {
        Ok(saved) => Ok(Saved {
            ahead,
            dirty,
            ..saved
        }),
        Err(failed) => Err(unsaved(Failed {
            attempts: run.attempts,
            ..failed
        })),
    }
}

/// Prepare a local candidate without consulting remotes or cached WIP refs.
/// This is **not** a save receipt. The caller must verify remote publication.
///
/// # Errors
/// Invalid member, missing HEAD, failed inspection or snapshot.
pub async fn prepare_local(root: &Path, request: &CheckpointRequest) -> Result<Saved, Failed> {
    super::LOCAL_ONLY
        .scope((), async {
            if !is_member_id(&request.member) {
                return Err(Failed::new(FailKind::Other, "invalid member"));
            }
            let head = head_of(root).await?;
            let (ahead, dirty) = unsaved_lists(root)
                .await
                .map_err(|_| Failed::new(FailKind::Other, "workspace inspection failed"))?;
            let run = Run {
                root,
                request,
                head: &head,
                refname: wip_ref(&request.member, &head.branch),
                given: None,
                drop: Vec::new(),
                attempts: 1,
            };
            let made = run
                .make(None)
                .await?
                .map_err(|_| Failed::new(FailKind::Other, "unexpected cached snapshot"))?;
            let mut candidate = run.saved(&made.sha, &made.tree, made.flagged, false, false);
            candidate.ahead = ahead;
            candidate.dirty = dirty;
            Ok(candidate)
        })
        .await
}

/// Link the broker-supplied previous tip, not any cached workspace ref.
///
/// # Errors
/// Invalid or unreadable parent, or failure to create the linked commit.
pub async fn link_previous(
    root: &Path,
    candidate: &mut Saved,
    previous: &str,
) -> Result<(), Failed> {
    if previous.len() != 40 || !previous.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(Failed::new(FailKind::Other, "invalid previous commit"));
    }
    super::LOCAL_ONLY
        .scope((), async {
            let failure = |_| Failed::new(FailKind::Other, "cannot link previous checkpoint");
            let old_head = git(root, "rev-parse", &["--verify", &format!("{previous}^1")])
                .await
                .map_err(failure)?;
            let text = git(root, "log", &["-1", "--format=%B", &candidate.sha])
                .await
                .map_err(failure)?;
            candidate.regressed = !is_ancestor(root, &old_head, &candidate.head).await;
            candidate.sha = commit(root, &candidate.tree, &[&candidate.head, previous], &text)
                .await
                .map_err(failure)?;
            Ok(())
        })
        .await
}

/// One checkpoint's tries.
struct Run<'a> {
    root: &'a Path,
    request: &'a CheckpointRequest,
    refname: String,
    head: &'a Head,
    /// The tree to checkpoint instead of `root`'s working tree
    given: Option<&'a Carried>,
    /// Untracked files left out after the remote refused them
    drop: Vec<String>,
    attempts: u32,
}

/// The previous checkpoint of a ref, as this workspace knows it.
struct Previous {
    sha: String,
    head: String,
    tree: String,
}

/// A checkpoint commit made, not yet pushed.
struct Made {
    sha: String,
    tree: Tree,
    flagged: Vec<String>,
    regressed: bool,
}

impl Run<'_> {
    /// Make and push until confirmed or out of retries.
    async fn go(&mut self) -> Result<Saved, Failed> {
        let mut races = 0;
        let mut waits = self.request.backoff.iter();
        let mut dropped_secrets = false;
        loop {
            let previous = self.previous().await;
            let made = match self.make(previous.as_ref()).await? {
                Ok(made) => made,
                Err(unchanged) => return Ok(unchanged),
            };
            self.attempts += 1;
            let Err(stderr) = self.push(&made.sha).await else {
                return self.confirm(made).await;
            };
            let kind = classify(&stderr);
            match kind {
                Refusal::Moved if races < MAX_RACES => {
                    races += 1;
                    self.fetch().await;
                }
                Refusal::Failed(FailKind::Network) => match waits.next() {
                    Some(wait) => tokio::time::sleep(*wait).await,
                    None => return Err(Failed::new(FailKind::Network, stderr)),
                },
                Refusal::Failed(FailKind::SecretRejected) if !dropped_secrets => {
                    dropped_secrets = true;
                    let untracked = made.tree.untracked;
                    let flagged = made.flagged.into_iter().filter(|p| untracked.contains(p));
                    self.drop.extend(flagged);
                }
                Refusal::Moved => return Err(Failed::new(FailKind::Other, stderr)),
                Refusal::Failed(kind) => return Err(Failed::new(kind, stderr)),
            }
        }
    }

    /// The checkpoint commit of the workspace now; `Err` with the saved
    /// checkpoint when the remote holds this state already.
    async fn make(&self, previous: Option<&Previous>) -> Result<Result<Made, Saved>, Failed> {
        let other = |e: GitToolError| Failed::new(FailKind::Other, e.to_string());
        let tree = match self.given {
            None => build_tree(self.root, self.request.max_bytes, &self.drop).await,
            Some(carried) => carried.tree_without(self.root, &self.drop).await,
        }
        .map_err(other)?;
        if let Some(previous) = previous.filter(|p| p.head == self.head.head && p.tree == tree.tree)
        {
            return Ok(Err(self.saved(
                &previous.sha,
                &tree,
                Vec::new(),
                false,
                true,
            )));
        }
        let flagged = match self.given {
            None => scan::scan(self.root, &tree.tree).await,
            Some(carried) => scan::scan_tree(self.root, &carried.head, &tree.tree).await,
        };
        let regressed = match previous {
            Some(previous) => !is_ancestor(self.root, &previous.head, &self.head.head).await,
            None => false,
        };
        let text = message(self.request, self.head, &tree.skipped, &flagged);
        let mut parents = vec![self.head.head.as_str()];
        if let Some(previous) = previous {
            parents.push(&previous.sha);
        }
        let sha = commit(self.root, &tree.tree, &parents, &text)
            .await
            .map_err(other)?;
        Ok(Ok(Made {
            sha,
            tree,
            flagged,
            regressed,
        }))
    }

    /// The previous checkpoint of the ref, from the local ref of its name.
    async fn previous(&self) -> Option<Previous> {
        let sha = git_ok(
            self.root,
            "rev-parse",
            &["-q", "--verify", &format!("{}^{{commit}}", self.refname)],
        )
        .await?;
        let head = git_ok(self.root, "rev-parse", &[&format!("{sha}^1")]).await?;
        let tree = git_ok(self.root, "rev-parse", &[&format!("{sha}^{{tree}}")]).await?;
        Some(Previous { sha, head, tree })
    }

    /// Push `sha` to the ref; git's stderr when it is refused.
    async fn push(&self, sha: &str) -> Result<(), String> {
        let refspec = format!("{sha}:{}", self.refname);
        let args = ["-q", "--no-verify", "origin", refspec.as_str()];
        match git_env(self.root, "push", &args, &[], NETWORK).await {
            Ok(_) => Ok(()),
            Err(GitToolError::NonZeroExit { stderr, .. }) => Err(stderr),
            Err(GitToolError::Timeout(..)) => Err("operation timed out".to_string()),
            Err(other) => Err(other.to_string()),
        }
    }

    /// Take the ref as the remote has it now; drop the local one when the
    /// remote has none.
    async fn fetch(&self) {
        let refspec = format!("+{0}:{0}", self.refname);
        let args = ["-q", "--no-tags", "origin", refspec.as_str()];
        if let Err(error) = git_env(self.root, "fetch", &args, &[], NETWORK).await {
            if error.to_string().contains("couldn't find remote ref") {
                let _ = git(self.root, "update-ref", &["-d", &self.refname]).await;
            }
        }
    }

    /// Check the remote holds `made`, then record it here.
    async fn confirm(&self, made: Made) -> Result<Saved, Failed> {
        let listed = git_env(
            self.root,
            "ls-remote",
            &["origin", &self.refname],
            &[],
            NETWORK,
        )
        .await
        .map_err(|e| Failed::new(FailKind::Network, format!("pushed, but not confirmed: {e}")))?;
        let on_remote = listed.split_whitespace().next() == Some(made.sha.as_str());
        if !on_remote {
            return Err(Failed::new(
                FailKind::Other,
                format!(
                    "pushed, but the remote shows {} at another commit",
                    self.refname
                ),
            ));
        }
        let _ = git(self.root, "update-ref", &[&self.refname, &made.sha]).await;
        Ok(self.saved(&made.sha, &made.tree, made.flagged, made.regressed, false))
    }

    fn saved(
        &self,
        sha: &str,
        tree: &Tree,
        flagged: Vec<String>,
        regressed: bool,
        unchanged: bool,
    ) -> Saved {
        Saved {
            sha: sha.to_string(),
            refname: self.refname.clone(),
            branch: self.head.branch.clone(),
            head: self.head.head.clone(),
            tree: tree.tree.clone(),
            at_ms: self.request.now_ms,
            skipped: tree.skipped.clone(),
            flagged,
            regressed,
            unchanged,
            attempts: self.attempts,
            ..Saved::default()
        }
    }
}

/// Whether `ancestor` is in `head`'s history.
pub(super) async fn is_ancestor(root: &Path, ancestor: &str, head: &str) -> bool {
    git(root, "merge-base", &["--is-ancestor", ancestor, head])
        .await
        .is_ok()
}

/// How the remote refused a push.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refusal {
    /// Another push moved the ref: fetch it and make the checkpoint again
    Moved,
    Failed(FailKind),
}

/// What git's `stderr` of a refused push means.
pub(super) fn classify(stderr: &str) -> Refusal {
    let lower = stderr.to_ascii_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| lower.contains(m));
    if has(&[
        "push protection",
        "gh013",
        "secret scanning",
        "contains secrets",
    ]) {
        Refusal::Failed(FailKind::SecretRejected)
    } else if stderr_looks_remote_exhausted(stderr)
        || has(&[
            "gh001",
            "large files detected",
            "exceeds",
            "too large",
            "pack exceeds",
        ])
    {
        Refusal::Failed(FailKind::Size)
    } else if stderr_looks_unauthorized(stderr) {
        Refusal::Failed(FailKind::Auth)
    } else if has(&[
        "non-fast-forward",
        "fetch first",
        "stale info",
        "[rejected]",
    ]) {
        Refusal::Moved
    } else if stderr_looks_transient(stderr) || has(&["timed out", "could not resolve host"]) {
        Refusal::Failed(FailKind::Network)
    } else {
        Refusal::Failed(FailKind::Other)
    }
}
