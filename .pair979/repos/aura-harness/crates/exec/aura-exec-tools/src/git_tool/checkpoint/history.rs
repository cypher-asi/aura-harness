//! A member's checkpoints over time, and what is done with them later:
//! listing them for `recover_work` (R5.2), making one the newest of a
//! member so its next start restores it, and deleting a branch's or a
//! member's refs once they are no longer needed (R7.1).
//!
//! The checkpoints of one ref form a chain through their second parents,
//! so every one ever confirmed is still on the remote until its ref is
//! deleted.

use std::path::Path;

use super::remote::{classify, Refusal};
use super::snapshot::{commit, trailer};
use super::{
    git, git_env, git_ok, is_member_id, wip_ref, FailKind, Failed, Saved, NETWORK, STEP, WIP_PREFIX,
};

/// Most checkpoints listed per ref.
const MAX_CHAIN: usize = 50;

/// One checkpoint, as `recover_work` lists it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Listed {
    pub sha: String,
    /// When it was taken, Unix ms
    pub at_ms: u64,
    /// The branch it holds
    pub branch: String,
    /// That branch's tip in it
    pub head: String,
    /// Uncommitted and untracked files it holds beyond the tip
    pub files: usize,
}

/// `member`'s checkpoints on `origin`, newest first, fetched into `root`.
///
/// # Errors
/// [`Failed`] when the member id is bad or the fetch fails.
pub async fn list_checkpoints(root: &Path, member: &str) -> Result<Vec<Listed>, Failed> {
    fetch_member(root, member).await?;
    let prefix = format!("{WIP_PREFIX}{member}/");
    let refs = git_ok(root, "for-each-ref", &["--format=%(objectname)", &prefix])
        .await
        .unwrap_or_default();
    let mut listed: Vec<Listed> = Vec::new();
    for tip in refs.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut next = Some(tip.to_string());
        while let Some(sha) = next.take() {
            if listed.len() >= MAX_CHAIN * 4 || listed.iter().any(|l| l.sha == sha) {
                break;
            }
            let Some(found) = read(root, &sha).await else {
                break;
            };
            listed.push(found);
            next = git_ok(root, "rev-parse", &["-q", "--verify", &format!("{sha}^2")]).await;
        }
    }
    listed.sort_by_key(|l| std::cmp::Reverse(l.at_ms));
    Ok(listed)
}

/// Fetch `member`'s checkpoint refs from `origin` into `root`.
async fn fetch_member(root: &Path, member: &str) -> Result<(), Failed> {
    if !is_member_id(member) {
        return Err(Failed::new(
            FailKind::Other,
            format!("{member:?} is no member id"),
        ));
    }
    let refspec = format!("+{WIP_PREFIX}{member}/*:{WIP_PREFIX}{member}/*");
    git_env(
        root,
        "fetch",
        &["-q", "--no-tags", "origin", &refspec],
        &[],
        NETWORK,
    )
    .await
    .map(|_| ())
    .map_err(|e| Failed::new(FailKind::Network, e.to_string()))
}

/// Checkpoint `sha` as `recover_work` lists it.
async fn read(root: &Path, sha: &str) -> Option<Listed> {
    let message = git_ok(root, "log", &["-1", "--format=%B", sha]).await?;
    let at_ms = trailer(&message, "Aura-Time")?.parse().ok()?;
    let branch = trailer(&message, "Aura-Branch")?.to_string();
    let head = git_ok(root, "rev-parse", &[&format!("{sha}^1")]).await?;
    let files = git_ok(root, "diff", &["--name-only", &head, sha])
        .await
        .map_or(0, |out| out.lines().count());
    Some(Listed {
        sha: sha.to_string(),
        at_ms,
        branch,
        head,
        files,
    })
}

/// Make checkpoint `sha` (any member's, fetched into `root`) the newest
/// checkpoint of `member` on `origin`, taken at `now_ms`: its next start
/// restores it. The previous newest stays in the chain.
///
/// # Errors
/// [`Failed`] when `sha` is no checkpoint or the push isn't confirmed.
pub async fn adopt(root: &Path, sha: &str, member: &str, now_ms: u64) -> Result<Saved, Failed> {
    let other = |e: super::super::GitToolError| Failed::new(FailKind::Other, e.to_string());
    if !is_member_id(member) || !is_hex(sha) {
        return Err(Failed::new(FailKind::Other, "bad member id or checkpoint"));
    }
    let found = read(root, sha)
        .await
        .ok_or_else(|| Failed::new(FailKind::Other, format!("{sha} is no checkpoint here")))?;
    let refname = wip_ref(member, &found.branch);
    let tree = git(root, "rev-parse", &[&format!("{sha}^{{tree}}")])
        .await
        .map_err(other)?;
    for _ in 0..3 {
        let fetch = format!("+{refname}:{refname}");
        let _ = git_env(
            root,
            "fetch",
            &["-q", "--no-tags", "origin", &fetch],
            &[],
            NETWORK,
        )
        .await;
        let previous = git_ok(root, "rev-parse", &["-q", "--verify", &refname]).await;
        let text = recovered_message(&found, member, sha, now_ms);
        let mut parents = vec![found.head.as_str()];
        if let Some(previous) = previous.as_deref() {
            parents.push(previous);
        }
        let new = commit(root, &tree, &parents, &text).await.map_err(other)?;
        let refspec = format!("{new}:{refname}");
        match git_env(
            root,
            "push",
            &["-q", "--no-verify", "origin", &refspec],
            &[],
            NETWORK,
        )
        .await
        {
            Ok(_) => return confirm(root, &refname, &new, &found, now_ms).await,
            Err(e) => match classify(&e.to_string()) {
                Refusal::Moved => continue,
                Refusal::Failed(kind) => return Err(Failed::new(kind, e.to_string())),
            },
        }
    }
    Err(Failed::new(FailKind::Other, "the ref kept moving"))
}

/// The message of checkpoint `found` (`sha`) recovered for `member`.
fn recovered_message(found: &Listed, member: &str, sha: &str, now_ms: u64) -> String {
    format!(
        "aura checkpoint of {0} (recovered)\n\nAura-Member: {member}\nAura-Branch: {0}\nAura-Head: {1}\nAura-Time: {now_ms}\nAura-Recovered-From: {sha}\n",
        found.branch, found.head
    )
}

/// Check `origin` holds `sha` at `refname`, and record it here.
async fn confirm(
    root: &Path,
    refname: &str,
    sha: &str,
    found: &Listed,
    now_ms: u64,
) -> Result<Saved, Failed> {
    let listed = git_env(root, "ls-remote", &["origin", refname], &[], NETWORK)
        .await
        .map_err(|e| Failed::new(FailKind::Network, e.to_string()))?;
    if listed.split_whitespace().next() != Some(sha) {
        return Err(Failed::new(
            FailKind::Other,
            "pushed, but not confirmed on the remote",
        ));
    }
    let _ = git(root, "update-ref", &[refname, sha]).await;
    Ok(Saved {
        sha: sha.to_string(),
        refname: refname.to_string(),
        branch: found.branch.clone(),
        head: found.head.clone(),
        at_ms: now_ms,
        attempts: 1,
        ..Saved::default()
    })
}

fn is_hex(sha: &str) -> bool {
    (7..=64).contains(&sha.len()) && sha.chars().all(|c| c.is_ascii_hexdigit())
}

/// Which checkpoint refs [`delete_refs`] deletes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which<'a> {
    /// Only a snapshot fully covered by this landed commit.
    Landed { branch: &'a str, head: &'a str },
    /// Every ref of this member: archived past its window
    Member(&'a str),
}

/// Delete the checkpoint refs `which` names from `origin` and from
/// `root`. Returns the refs deleted.
///
/// # Errors
/// [`Failed`] when `origin` can't be read or refuses the delete.
pub async fn delete_refs(root: &Path, which: Which<'_>) -> Result<Vec<String>, Failed> {
    let pattern = format!("{WIP_PREFIX}*");
    let listed = git_env(root, "ls-remote", &["origin", &pattern], &[], NETWORK)
        .await
        .map_err(|e| Failed::new(FailKind::Network, e.to_string()))?;
    let mut deleted = Vec::new();
    for (sha, name) in listed.lines().filter_map(|line| line.split_once('\t')) {
        if !matches_ref(name, which) || !is_object_id(sha) {
            continue;
        }
        if let Which::Landed { head, .. } = which {
            if !covered(root, name, sha, head).await {
                continue;
            }
        }
        // A later checkpoint may arrive between inspection and deletion.
        let lease = format!("--force-with-lease={name}:{sha}");
        let delete = format!(":{name}");
        git_env(
            root,
            "push",
            &["-q", "--no-verify", &lease, "origin", &delete],
            &[],
            NETWORK,
        )
        .await
        .map_err(|e| Failed::new(FailKind::Other, e.to_string()))?;
        // Only remove the same tip locally, never a newer recovery point.
        let _ = git_env(root, "update-ref", &["-d", name, sha], &[], STEP).await;
        deleted.push(name.to_string());
    }
    Ok(deleted)
}

fn is_object_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && is_hex(value)
}

/// The snapshot must have no work beyond its first parent, and that
/// parent must have landed. On any uncertainty leave it for recovery.
async fn covered(root: &Path, name: &str, sha: &str, landed: &str) -> bool {
    if !is_object_id(landed) {
        return false;
    }
    if git_ok(root, "cat-file", &["-e", sha]).await.is_none()
        && git_env(
            root,
            "fetch",
            &["--no-write-fetch-head", "--no-tags", "origin", name],
            &[],
            NETWORK,
        )
        .await
        .is_err()
    {
        return false;
    }
    let parent = format!("{sha}^1");
    git_ok(
        root,
        "diff",
        &["--quiet", "--no-ext-diff", &parent, sha, "--"],
    )
    .await
    .is_some()
        && git_ok(root, "merge-base", &["--is-ancestor", &parent, landed])
            .await
            .is_some()
}

/// Whether checkpoint ref `refname` (`refs/aura/wip/<member>/<branch>`)
/// is one `which` names.
pub(crate) fn matches_ref(refname: &str, which: Which<'_>) -> bool {
    let Some((member, branch)) = refname
        .strip_prefix(WIP_PREFIX)
        .and_then(|rest| rest.split_once('/'))
    else {
        return false;
    };
    match which {
        Which::Landed { branch: wanted, .. } => branch == wanted,
        Which::Member(wanted) => member == wanted,
    }
}
