//! A branch read off a machine whose node can't bundle it.
//!
//! A managed machine's node is installed at launch and can't be updated
//! in place, so a machine from before the bundle route keeps a node
//! without it. Such a node still serves its workspace's files
//! (`/api/read-file-part`), and a commit git has not packed yet is one
//! file per object under `.git/objects`. The hub reads the shipped
//! commit's objects that the project lacks, checks each one
//! ([`delta::loose`]) and takes the branch from the scratch repository
//! they are kept in.
//!
//! # Invariants
//!
//! - Only `.git/objects/<id>` files of ids reached from the shipped
//!   commit are read, each id checked to be hex before it names a path.
//! - What is read is bounded: [`MAX_OBJECTS`] objects,
//!   [`MAX_OBJECT_BYTES`] each as stored and inflated, and
//!   [`BRANCH_BUNDLE_LIMIT`] in all.
//! - An object git gives another id than the one asked for stops the
//!   read; nothing of it reaches the project.
//!
//! # Failure modes
//!
//! A machine that packed its objects (`git gc`, which git runs on its
//! own only after several thousand loose objects) has no file to read:
//! the read fails saying so, and the branch stays on the machine.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use super::ship_home::{already_there, blocking};
use crate::delta::loose::{children, inflate, ObjectKind, Scratch};
use crate::delta::{self, BRANCH_BUNDLE_LIMIT};
use crate::hub::node_client::{NodeClient, MAX_FILE_PART};
use crate::workspace::is_object_id;
use crate::{CloudError, CloudResult};

/// Most objects read for one ship.
const MAX_OBJECTS: usize = 5_000;
/// Largest object read, as stored and as inflated.
const MAX_OBJECT_BYTES: u64 = 32 * 1024 * 1024;

fn failed(node: &NodeClient, message: impl std::fmt::Display) -> CloudError {
    CloudError::Node {
        node: node.node().to_string(),
        op: "read the shipped branch",
        message: message.to_string(),
    }
}

/// The bytes of the loose object file of `id` on `node`'s machine.
async fn object_file(node: &NodeClient, id: &str) -> CloudResult<Vec<u8>> {
    let (fan, rest) = id.split_at(2);
    let path = format!(".git/objects/{fan}/{rest}");
    let mut bytes = Vec::new();
    loop {
        let part = node
            .read_file_part(&path, bytes.len() as u64, MAX_FILE_PART)
            .await
            .map_err(|err| {
                failed(
                    node,
                    format!(
                        "object {id} is not a file on the machine ({err}). Its node is older \
                         than this app and can't bundle a branch, and git there has packed its \
                         objects, so the branch can't be read; place the agent on a new machine"
                    ),
                )
            })?;
        if part.file_size > MAX_OBJECT_BYTES {
            return Err(failed(node, format!("object {id} is too large to read")));
        }
        let got = part.bytes.len();
        bytes.extend_from_slice(&part.bytes);
        if bytes.len() as u64 >= part.file_size {
            return Ok(bytes);
        }
        if got == 0 {
            return Err(failed(node, format!("object {id} ended early")));
        }
    }
}

/// Read from `node` every object `head` reaches that `project` lacks,
/// into a scratch repository with `branch` at `head`. `None` when the
/// project has `head` already.
///
/// # Errors
///
/// When an object can't be read, is not what its id says, or the read
/// passes its bounds.
async fn loose_branch(
    node: &NodeClient,
    project: &Path,
    branch: &str,
    head: &str,
) -> CloudResult<Option<Arc<Scratch>>> {
    if !is_object_id(head) {
        return Err(failed(node, format!("refusing commit {head:?}")));
    }
    let at = project.to_path_buf();
    let scratch = blocking("make a scratch repo", move || Scratch::beside(&at)).await??;
    let scratch = Arc::new(scratch);
    let mut wanted = missing(&scratch, vec![head.to_string()]).await?;
    if wanted.is_empty() {
        return Ok(None);
    }
    let mut seen: HashSet<String> = wanted.iter().cloned().collect();
    let mut read = 0u64;
    let mut first = true;
    while let Some(id) = wanted.pop() {
        if seen.len() > MAX_OBJECTS {
            return Err(failed(
                node,
                format!("the branch has more than {MAX_OBJECTS} new objects"),
            ));
        }
        let raw = object_file(node, &id).await?;
        read += raw.len() as u64;
        if read > BRANCH_BUNDLE_LIMIT {
            return Err(failed(node, "the branch's new objects are too large"));
        }
        let (kind, named) = keep(node, &scratch, &id, raw, head.len()).await?;
        if std::mem::take(&mut first) && kind != ObjectKind::Commit {
            return Err(failed(node, format!("{head} is not a commit")));
        }
        let unseen: Vec<String> = named.into_iter().filter(|id| !seen.contains(id)).collect();
        for id in missing(&scratch, unseen).await? {
            if seen.insert(id.clone()) {
                wanted.push(id);
            }
        }
    }
    let (kept, name, tip) = (Arc::clone(&scratch), branch.to_string(), head.to_string());
    blocking("check the shipped branch", move || kept.point(&name, &tip)).await??;
    tracing::info!(node = node.node(), %branch, %head, objects = seen.len(), bytes = read, "read a shipped branch from the machine's object files");
    Ok(Some(scratch))
}

/// Take the branch of `push` from `node`'s object files into `project`
/// ([`delta::fetch_shipped`]), checking that the pushed commit is on it;
/// with nothing to read, that the project has the commit and `origin`
/// does too. Returns whether the project has an `origin`.
///
/// # Errors
///
/// As [`loose_branch`], or when the commit is not one to publish.
pub(super) async fn take_loose(
    node: &NodeClient,
    project: &Path,
    push: &aura_exec_merge_queue::QueuedPush,
) -> CloudResult<bool> {
    let read = loose_branch(node, project, &push.branch, &push.head).await?;
    let (project, branch, head) = (
        project.to_path_buf(),
        push.branch.clone(),
        push.head.clone(),
    );
    let Some(scratch) = read else {
        let checked = move || already_there(&project, &branch, &head);
        return blocking("check the shipped commit", checked).await?;
    };
    blocking("fetch the shipped branch", move || {
        delta::fetch_shipped(&project, scratch.path(), &branch, &head)
            .map(|()| delta::origin_url(&project).is_some())
    })
    .await?
}

/// Those of `ids` neither the project nor `scratch` has.
async fn missing(scratch: &Arc<Scratch>, ids: Vec<String>) -> CloudResult<Vec<String>> {
    if ids.is_empty() {
        return Ok(ids);
    }
    let scratch = Arc::clone(scratch);
    blocking("look for the branch's objects", move || {
        scratch.missing(&ids)
    })
    .await?
}

/// Check and keep the object file `raw` as `id`; its kind and the
/// objects it names.
async fn keep(
    node: &NodeClient,
    scratch: &Arc<Scratch>,
    id: &str,
    raw: Vec<u8>,
    id_len: usize,
) -> CloudResult<(ObjectKind, Vec<String>)> {
    let (scratch, name) = (Arc::clone(scratch), id.to_string());
    let kept = blocking("keep an object of the branch", move || {
        let (kind, body) = inflate(&raw, MAX_OBJECT_BYTES)?;
        let named = children(kind, &body, id_len)?;
        Ok::<_, &'static str>(scratch.store(&name, kind, &body).map(|()| (kind, named)))
    })
    .await?;
    match kept {
        Ok(stored) => stored,
        Err(why) => Err(failed(node, format!("object {id} is {why}"))),
    }
}
