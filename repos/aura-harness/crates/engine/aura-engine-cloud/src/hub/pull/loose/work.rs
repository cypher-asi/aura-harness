//! A workspace's work read off its machine for a checkpoint: the commits
//! of its branch the project lacks, and its working tree.
//!
//! The hub saves a managed member's checkpoint itself
//! (`hub/checkpoint/carried.rs`), so it needs the objects of the branch
//! tip and of the working tree, which the node's patch route has just
//! written as a tree. Both are read here from the machine's object
//! files, as a shipped branch is from a node without the bundle route.
//!
//! # Invariants
//!
//! - The commits are read whole or the read fails: a checkpoint never
//!   holds a branch with a commit missing.
//! - A file of the working tree is left out, and said to be, when it is
//!   larger than an object read from a machine may be, when the files
//!   read pass the checkpoint's size limit, or when the read would pass
//!   [`BRANCH_BUNDLE_LIMIT`]. Folders are never left out.
//! - Every object is checked as a shipped one is: kept only under the id
//!   it was asked for.
//! - The machine names the commit and the tree. One the project has
//!   already is not read again, so a machine could name an object only
//!   this computer holds; it would have to know its id, which is to know
//!   its content, and the checkpoint goes to the member's own private
//!   ref, never to a branch.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use super::{blocking, failed_as, missing, object_part, Reading, MAX_OBJECT_BYTES};
use crate::delta::loose::{peek, ObjectKind, Scratch, PEEK_BYTES};
use crate::delta::BRANCH_BUNDLE_LIMIT;
use crate::hub::node_client::{NodeClient, MAX_FILE_PART};
use crate::workspace::is_object_id;
use crate::{CloudError, CloudResult};

/// How much of an object file is asked for first: enough for most
/// objects whole, and for any to say what it is and how large, so a file
/// that will be left on the machine costs one small read each time.
const FIRST_PART: u64 = 64 * 1024;

// `stays` peeks at the first part: a shorter one would read every large
// file whole instead of leaving it on the machine.
const _: () = assert!(FIRST_PART >= PEEK_BYTES as u64);

/// What a read for a checkpoint is called in its failures.
const OP: &str = "read the workspace's work";

/// A workspace's work, read.
pub(in crate::hub) struct WorkRead {
    /// Where the objects the project lacked are kept
    pub(in crate::hub) scratch: Arc<Scratch>,
    /// How many objects were read
    pub(in crate::hub) objects: usize,
    /// The files of the working tree that were not read, by object id
    pub(in crate::hub) left_out: HashSet<String>,
}

fn failed(node: &NodeClient, message: impl std::fmt::Display) -> CloudError {
    failed_as(node, OP, message)
}

/// The whole loose object file of `id`, whose first part is `first`.
async fn rest_of(node: &NodeClient, id: &str, first: Vec<u8>, size: u64) -> CloudResult<Vec<u8>> {
    let mut bytes = first;
    while (bytes.len() as u64) < size {
        let part = object_part(node, id, bytes.len() as u64, MAX_FILE_PART).await?;
        if part.bytes.is_empty() {
            return Err(failed(node, format!("object {id} ended early")));
        }
        bytes.extend_from_slice(&part.bytes);
    }
    Ok(bytes)
}

/// A read of work in progress, and how much of the size limit is left.
struct WorkReading<'a> {
    reading: Reading<'a>,
    /// What the files of the working tree may still inflate to
    room: u64,
    left_out: HashSet<String>,
}

impl WorkReading<'_> {
    /// Ask for those of `ids` the project lacks.
    async fn want(&mut self, ids: Vec<String>) -> CloudResult<()> {
        for id in missing(&self.reading.scratch, ids).await? {
            if self.reading.seen.insert(id.clone()) {
                self.reading.wanted.push(id);
            }
        }
        Ok(())
    }

    /// Read every object asked for. With `files_may_stay`, a file past a
    /// bound is left on the machine instead of failing the read.
    async fn read_all(&mut self, files_may_stay: bool) -> CloudResult<()> {
        while let Some(id) = self.reading.wanted.pop() {
            let node = self.reading.node;
            let first = object_part(node, &id, 0, FIRST_PART).await.map_err(|err| {
                failed(
                    node,
                    format!(
                        "object {id} could not be read from the machine's files ({err}). When \
                         git there has packed its objects its work can't be read this way: have \
                         the member ship its branch instead"
                    ),
                )
            })?;
            if files_may_stay && self.stays(&first.bytes, first.file_size) {
                self.left_out.insert(id);
                continue;
            }
            if first.file_size > MAX_OBJECT_BYTES {
                return Err(failed(node, format!("object {id} is too large to read")));
            }
            let raw = rest_of(node, &id, first.bytes, first.file_size).await?;
            self.reading.keep(&id, raw).await?;
        }
        Ok(())
    }

    /// Whether the object file that starts with `start` and is `stored`
    /// bytes long is a file to leave on the machine; one that is read
    /// takes its size out of the room left.
    fn stays(&mut self, start: &[u8], stored: u64) -> bool {
        let Some((ObjectKind::Blob, size)) = peek(start) else {
            return false;
        };
        let past_a_bound = stored > MAX_OBJECT_BYTES
            || size > MAX_OBJECT_BYTES
            || size > self.room
            || self.reading.bytes.saturating_add(stored) > BRANCH_BUNDLE_LIMIT;
        if !past_a_bound {
            self.room -= size;
        }
        past_a_bound
    }
}

/// Read from `node` what `head` and `tree` reach that `project` lacks,
/// into a scratch repository beside it. The files of `tree` read may
/// inflate to `max_bytes` in all; those past it are left out.
///
/// # Errors
///
/// When an id is refused, an object can't be read or is not what its id
/// says, or the commits and folders alone pass the read's bounds.
pub(in crate::hub) async fn read_work(
    node: &NodeClient,
    project: &Path,
    (head, tree): (&str, &str),
    max_bytes: u64,
) -> CloudResult<WorkRead> {
    if !is_object_id(head) || !is_object_id(tree) || head.len() != tree.len() {
        return Err(failed(node, format!("refusing {tree:?} on {head:?}")));
    }
    let at = project.to_path_buf();
    let scratch = blocking("make a scratch repo", move || Scratch::beside(&at)).await??;
    let mut work = WorkReading {
        reading: Reading {
            node,
            op: OP,
            scratch: Arc::new(scratch),
            seen: HashSet::new(),
            wanted: Vec::new(),
            bytes: 0,
        },
        room: max_bytes,
        left_out: HashSet::new(),
    };
    work.want(vec![head.to_string()]).await?;
    work.read_all(false).await?;
    work.want(vec![tree.to_string()]).await?;
    work.read_all(true).await?;
    let objects = work.reading.seen.len() - work.left_out.len();
    tracing::debug!(node = node.node(), %head, %tree, objects, bytes = work.reading.bytes, left_out = work.left_out.len(), "read a workspace's work from the machine's object files");
    Ok(WorkRead {
        scratch: work.reading.scratch,
        objects,
        left_out: work.left_out,
    })
}
