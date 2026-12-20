//! Where a machine's workspace is, read from its git files: the branch
//! `HEAD` names and the commit that branch is at.
//!
//! Every node serves its workspace's files (`/api/read-file-part`), also
//! one from before the routes a current node has, so this works on any
//! managed machine. Nothing is run there and nothing changes.

use aura_exec_tools::git_tool::checkpoint::DETACHED;

use crate::hub::node_client::{NodeClient, MAX_FILE_PART};
use crate::workspace::{is_branch_name, is_object_id};
use crate::{CloudError, CloudResult};

/// Largest `packed-refs` read.
const MAX_REFS_BYTES: u64 = 16 * 1024 * 1024;

/// A workspace's branch ([`DETACHED`] for none) and that branch's tip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Position {
    pub(super) branch: String,
    pub(super) head: String,
}

/// What `.git/HEAD` says.
#[derive(Debug, PartialEq, Eq)]
enum HeadFile {
    Branch(String),
    Commit(String),
}

fn failed(node: &NodeClient, message: impl std::fmt::Display) -> CloudError {
    CloudError::Node {
        node: node.node().to_string(),
        op: "read where the workspace is",
        message: message.to_string(),
    }
}

/// The text of the workspace's file `path`, at most [`MAX_REFS_BYTES`].
async fn text_file(node: &NodeClient, path: &str) -> CloudResult<String> {
    let mut bytes = Vec::new();
    loop {
        let part = node
            .read_file_part(path, bytes.len() as u64, MAX_FILE_PART)
            .await?;
        if part.file_size > MAX_REFS_BYTES {
            return Err(failed(node, format!("{path} is too large to read")));
        }
        let got = part.bytes.len();
        bytes.extend_from_slice(&part.bytes);
        if bytes.len() as u64 >= part.file_size || got == 0 {
            return Ok(String::from_utf8_lossy(&bytes).into_owned());
        }
    }
}

/// What the text of a `HEAD` file names: a branch, or a commit when it
/// is detached. `None` for anything else, a ref that is no branch
/// included.
fn parse_head(text: &str) -> Option<HeadFile> {
    let text = text.trim();
    match text.strip_prefix("ref:") {
        Some(name) => {
            let branch = name.trim().strip_prefix("refs/heads/")?;
            is_branch_name(branch).then(|| HeadFile::Branch(branch.to_string()))
        }
        None => is_object_id(text).then(|| HeadFile::Commit(text.to_string())),
    }
}

/// The commit `refname` is at in the text of a `packed-refs` file.
fn packed_ref(text: &str, refname: &str) -> Option<String> {
    text.lines()
        .filter_map(|line| line.split_once(' '))
        .find(|(id, name)| name.trim() == refname && is_object_id(id))
        .map(|(id, _)| id.to_string())
}

/// Whether `err` is the node saying the file asked for does not exist.
fn is_missing(err: &CloudError) -> bool {
    matches!(err, CloudError::Node { message, .. } if message.starts_with("404"))
}

/// The commit `refname` of the workspace is at: from its own file, else
/// from `packed-refs`. `None` when the workspace has no such ref.
///
/// # Errors
///
/// When a file can't be read for another reason than not being there:
/// `packed-refs` may hold an older commit than the ref's own file, so it
/// never stands in for a file that only failed to answer.
pub(super) async fn read_ref(node: &NodeClient, refname: &str) -> CloudResult<Option<String>> {
    match text_file(node, &format!(".git/{refname}")).await {
        Ok(text) if is_object_id(text.trim()) => return Ok(Some(text.trim().to_string())),
        Ok(_) => return Err(failed(node, format!("{refname} holds no commit id"))),
        Err(err) if !is_missing(&err) => return Err(err),
        Err(_) => {}
    }
    match text_file(node, ".git/packed-refs").await {
        Ok(text) => Ok(packed_ref(&text, refname)),
        // A workspace whose refs were never packed has no such file.
        Err(err) if is_missing(&err) => Ok(None),
        Err(err) => Err(err),
    }
}

/// Where the workspace on `node`'s machine is now.
///
/// # Errors
///
/// When `HEAD` can't be read or names no branch or commit, or the
/// branch has no commit yet.
pub(super) async fn read_position(node: &NodeClient) -> CloudResult<Position> {
    let text = text_file(node, ".git/HEAD").await?;
    match parse_head(&text) {
        Some(HeadFile::Commit(head)) => Ok(Position {
            branch: DETACHED.to_string(),
            head,
        }),
        Some(HeadFile::Branch(branch)) => {
            let head = read_ref(node, &format!("refs/heads/{branch}")).await?;
            let head =
                head.ok_or_else(|| failed(node, format!("branch {branch} has no commit yet")))?;
            Ok(Position { branch, head })
        }
        None => Err(failed(node, "its HEAD names neither a branch nor a commit")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn a_head_file_names_a_branch_or_a_commit_and_nothing_else() {
        let branch = |name: &str| Some(HeadFile::Branch(name.to_string()));
        assert_eq!(
            parse_head("ref: refs/heads/aura/fix-rus1\n"),
            branch("aura/fix-rus1")
        );
        assert_eq!(parse_head("ref:refs/heads/main"), branch("main"));
        assert_eq!(
            parse_head(&format!("{ID}\n")),
            Some(HeadFile::Commit(ID.to_string()))
        );
        for bad in [
            "",
            "ref: refs/tags/v1",
            "ref: refs/heads/../../etc/passwd",
            "ref: refs/heads/-x",
            "0123",
            "ref: refs/heads/a b",
        ] {
            assert_eq!(parse_head(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_packed_ref_is_found_by_its_whole_name() {
        let other = "f".repeat(40);
        let text = format!(
            "# pack-refs with: peeled fully-peeled sorted\n{other} refs/heads/aura/fix\n^{ID}\n{ID} \
             refs/heads/aura/fix-rus1\nnot-an-id refs/heads/broken\n"
        );
        assert_eq!(
            packed_ref(&text, "refs/heads/aura/fix-rus1").as_deref(),
            Some(ID)
        );
        assert_eq!(
            packed_ref(&text, "refs/heads/aura/fix").as_deref(),
            Some(other.as_str())
        );
        assert_eq!(packed_ref(&text, "refs/heads/aura"), None);
        assert_eq!(packed_ref(&text, "refs/heads/broken"), None);
    }
}
