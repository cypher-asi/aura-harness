//! A branch read off a machine whose node can't bundle it.
//!
//! A managed machine's node is installed at launch and can't be updated
//! in place, so a machine from before the bundle route keeps a node
//! without it. Such a node still serves its workspace's files
//! (`/api/read-file-part`), and a commit git has not packed yet is one
//! file per object under `.git/objects`. The hub reads the shipped
//! commit's own object, then those it reaches that the project lacks,
//! checks each one ([`delta::loose`]) and takes the branch from the
//! scratch repository they are kept in.
//!
//! # Invariants
//!
//! - The shipped commit's own file is always read, also when the
//!   project has the commit: git storing it under the id asked for is
//!   what shows the machine holds that commit. A commit the project has
//!   and the machine gives no file for is published only when `origin`
//!   has it already, so a machine can't name a commit only this computer
//!   has.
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
//! the read fails saying so, and the branch stays on the machine. When
//! the project has the commit anyway, the refusal is the one of a
//! machine with nothing new, with why the file could not be read.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use super::ship_home::{already_there, blocking};
use crate::delta::loose::{children, inflate, ObjectKind, Scratch};
use crate::delta::{self, BRANCH_BUNDLE_LIMIT};
use crate::hub::node_client::{FilePart, NodeClient, MAX_FILE_PART};
use crate::workspace::is_object_id;
use crate::{CloudError, CloudResult};

mod work;
pub(in crate::hub) use work::read_work;

/// Most objects read for one ship.
const MAX_OBJECTS: usize = 5_000;
/// Largest object read, as stored and as inflated.
const MAX_OBJECT_BYTES: u64 = 32 * 1024 * 1024;

/// What a read for a ship is called in its failures.
const SHIP: &str = "read the shipped branch";

fn failed(node: &NodeClient, message: impl std::fmt::Display) -> CloudError {
    failed_as(node, SHIP, message)
}

/// A failure of the read called `op`.
fn failed_as(node: &NodeClient, op: &'static str, message: impl std::fmt::Display) -> CloudError {
    CloudError::Node {
        node: node.node().to_string(),
        op,
        message: message.to_string(),
    }
}

/// At most `len` bytes of the loose object file of `id` on `node`'s
/// machine, from `offset`.
async fn object_part(node: &NodeClient, id: &str, offset: u64, len: u64) -> CloudResult<FilePart> {
    let (fan, rest) = id.split_at(2);
    let path = format!(".git/objects/{fan}/{rest}");
    node.read_file_part(&path, offset, len).await
}

/// The bytes of the loose object file of `id` on `node`'s machine.
async fn object_file(node: &NodeClient, id: &str) -> CloudResult<Vec<u8>> {
    let mut bytes = Vec::new();
    loop {
        let part = object_part(node, id, bytes.len() as u64, MAX_FILE_PART)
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

/// What reading a shipped branch off a machine came to.
enum Loose {
    /// The machine's commit, in a scratch repository with the branch at it
    Read(Arc<Scratch>),
    /// The machine gave no file for the commit, which the project has:
    /// why the read failed
    NoFile(String),
}

/// A read in progress: what was read so far and what is still to read.
struct Reading<'a> {
    node: &'a NodeClient,
    /// What the read is called in its failures
    op: &'static str,
    scratch: Arc<Scratch>,
    seen: HashSet<String>,
    wanted: Vec<String>,
    bytes: u64,
}

impl Reading<'_> {
    /// Read the object file of `id` from the machine and keep it; its
    /// kind. The objects it names that the project lacks are read next.
    async fn take(&mut self, id: &str) -> CloudResult<ObjectKind> {
        let raw = object_file(self.node, id).await?;
        self.keep(id, raw).await
    }

    /// Keep the object file `raw` read as `id`, within the read's bounds.
    async fn keep(&mut self, id: &str, raw: Vec<u8>) -> CloudResult<ObjectKind> {
        self.bytes += raw.len() as u64;
        if self.bytes > BRANCH_BUNDLE_LIMIT {
            return Err(self.failed("the branch's new objects are too large"));
        }
        let (kind, named) = keep(self.node, self.op, &self.scratch, id, raw).await?;
        let unseen: Vec<String> = named
            .into_iter()
            .filter(|id| !self.seen.contains(id))
            .collect();
        for id in missing(&self.scratch, unseen).await? {
            if self.seen.insert(id.clone()) {
                self.wanted.push(id);
            }
        }
        if self.seen.len() > MAX_OBJECTS {
            return Err(self.failed(format!(
                "the branch has more than {MAX_OBJECTS} new objects"
            )));
        }
        Ok(kind)
    }

    fn failed(&self, message: impl std::fmt::Display) -> CloudError {
        failed_as(self.node, self.op, message)
    }
}

/// Read `head` from `node`, and every object it reaches that `project`
/// lacks, into a scratch repository with `branch` at `head`.
///
/// The commit's own object file is read whether or not the project has
/// the commit: the file is the proof that the machine holds it. A
/// project can have the commit already, under a ref that is neither a
/// branch of the agent's nor on `origin` (one made by hand, or kept by
/// an earlier fetch); the branch is then read with nothing more to
/// fetch, not taken for a machine with nothing new.
/// [`Loose::NoFile`] when the machine gives no file for a commit the
/// project has.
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
) -> CloudResult<Loose> {
    if !is_object_id(head) {
        return Err(failed(node, format!("refusing commit {head:?}")));
    }
    let at = project.to_path_buf();
    let scratch = blocking("make a scratch repo", move || Scratch::beside(&at)).await??;
    let scratch = Arc::new(scratch);
    let in_project = missing(&scratch, vec![head.to_string()]).await?.is_empty();
    let raw = match object_file(node, head).await {
        Ok(raw) => raw,
        Err(err) if in_project => return Ok(Loose::NoFile(err.to_string())),
        Err(err) => return Err(err),
    };
    let mut reading = Reading {
        node,
        op: SHIP,
        scratch,
        seen: HashSet::from([head.to_string()]),
        wanted: Vec::new(),
        bytes: 0,
    };
    if reading.keep(head, raw).await? != ObjectKind::Commit {
        return Err(failed(node, format!("{head} is not a commit")));
    }
    while let Some(id) = reading.wanted.pop() {
        reading.take(&id).await?;
    }
    let (kept, name, tip) = (
        Arc::clone(&reading.scratch),
        branch.to_string(),
        head.to_string(),
    );
    blocking("check the shipped branch", move || kept.point(&name, &tip)).await??;
    tracing::info!(node = node.node(), %branch, %head, in_project, objects = reading.seen.len(), bytes = reading.bytes, "read a shipped branch from the machine's object files");
    Ok(Loose::Read(reading.scratch))
}

/// Take the branch of `push` from `node`'s object files into `project`
/// ([`delta::fetch_shipped`]), checking that the pushed commit is on it;
/// when the machine has no file for a commit the project has, that
/// `origin` has the commit too. Returns whether the project has an
/// `origin`.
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
    let scratch = match read {
        Loose::Read(scratch) => scratch,
        Loose::NoFile(why) => {
            let checked = move || already_there(&project, &branch, &head);
            let there = blocking("check the shipped commit", checked).await?;
            return there.map_err(|err| unread(err, &why));
        }
    };
    blocking("fetch the shipped branch", move || {
        delta::fetch_shipped(&project, scratch.path(), &branch, &head)
            .map(|()| delta::origin_url(&project).is_some())
    })
    .await?
}

/// `refusal` of a commit the machine gave no file for, with `why` the
/// file could not be read: a node that failed to answer is then not
/// reported only as a machine with nothing new.
fn unread(refusal: CloudError, why: &str) -> CloudError {
    match refusal {
        CloudError::Repo { project, message } => CloudError::Repo {
            project,
            message: format!("{message} (the commit could not be read from the machine: {why})"),
        },
        other => other,
    }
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
    op: &'static str,
    scratch: &Arc<Scratch>,
    id: &str,
    raw: Vec<u8>,
) -> CloudResult<(ObjectKind, Vec<String>)> {
    let (scratch, name, id_len) = (Arc::clone(scratch), id.to_string(), id.len());
    let kept = blocking("keep an object of the branch", move || {
        let (kind, body) = inflate(&raw, MAX_OBJECT_BYTES)?;
        let named = children(kind, &body, id_len)?;
        Ok::<_, &'static str>(scratch.store(&name, kind, &body).map(|()| (kind, named)))
    })
    .await?;
    match kept {
        Ok(stored) => stored,
        Err(why) => Err(failed_as(node, op, format!("object {id} is {why}"))),
    }
}
