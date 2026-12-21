//! Git objects taken one by one into a scratch repository beside the
//! project: how a branch comes off a machine whose node can't bundle it,
//! and how a machine's uncommitted work comes off any machine for a
//! checkpoint.
//!
//! A node from before the bundle route still serves its workspace's
//! files, and a commit git has not packed yet is a file per object under
//! `.git/objects`. The hub reads those files, and this module checks and
//! keeps what they hold.
//!
//! # Invariants
//!
//! - Nothing a machine sends is trusted: each object is stored by git
//!   itself (`hash-object -w`), and kept only when the id git gives it is
//!   the id it was asked for under.
//! - The project is only read. The scratch repository borrows its
//!   objects through `objects/info/alternates` and is thrown away.
//! - An object's size is bounded before and after it is inflated.
//! - All of it is blocking IO: call it from `spawn_blocking`.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use super::{git, repo_error, NO_REPO_PROGRAMS};
use crate::error::{CloudError, CloudResult};
use crate::workspace::is_object_id;

/// What a loose object is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectKind {
    /// A commit: names its tree and its parents
    Commit,
    /// A tree: names blobs and trees
    Tree,
    /// A file's bytes
    Blob,
}

impl ObjectKind {
    const fn name(self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::Tree => "tree",
            Self::Blob => "blob",
        }
    }
}

/// Where [`Scratch::carry`] keeps the commit that holds a machine's work.
pub const CARRIER_REF: &str = "refs/heads/carried";

/// A bare repository that sees the project's objects and takes new ones.
pub struct Scratch {
    dir: tempfile::TempDir,
    project: std::path::PathBuf,
}

impl Scratch {
    /// A scratch repository of `project`'s object format that borrows its
    /// objects.
    ///
    /// # Errors
    ///
    /// When `project` is not a repository or the folder can't be made.
    pub fn beside(project: &Path) -> CloudResult<Self> {
        let dir = tempfile::tempdir().map_err(|err| CloudError::io("make a scratch repo", err))?;
        let format = git(project, &["rev-parse", "--show-object-format"])?;
        let format = format!("--object-format={}", format.trim());
        git(dir.path(), &["init", "-q", "--bare", &format])?;
        let common = git(
            project,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let objects = Path::new(common.trim()).join("objects");
        let alternates = dir.path().join("objects/info/alternates");
        std::fs::write(&alternates, format!("{}\n", objects.display()))
            .map_err(|err| CloudError::io("borrow the project's objects", err))?;
        Ok(Self {
            dir,
            project: project.to_path_buf(),
        })
    }

    /// Where it is: a repository `git fetch` takes as a remote.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    fn refuse(&self, message: impl Into<String>) -> CloudError {
        repo_error(&self.project, message)
    }

    /// `git args` here, fed `input`; its standard output.
    fn fed(&self, args: &[&str], input: &[u8]) -> CloudResult<Vec<u8>> {
        self.fed_with(args, input, &[])
    }

    /// [`Self::fed`] with `env` set for git.
    fn fed_with(
        &self,
        args: &[&str],
        input: &[u8],
        env: &[(&str, &std::ffi::OsStr)],
    ) -> CloudResult<Vec<u8>> {
        let failed = |err| CloudError::io(format!("run git {}", args.join(" ")), err);
        let mut child = Command::new("git")
            .arg("-C")
            .arg(self.path())
            .args(NO_REPO_PROGRAMS)
            .args(args)
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(failed)?;
        // Written from a thread of its own: git answers as it reads, and
        // a pipe filled on both ends would stop them both.
        let mut stdin = child.stdin.take();
        let output = std::thread::scope(|scope| {
            scope.spawn(|| {
                if let Some(mut stdin) = stdin.take() {
                    // A git that stopped reading says why by its exit.
                    let _ = stdin.write_all(input);
                }
            });
            child.wait_with_output()
        })
        .map_err(failed)?;
        if !output.status.success() {
            return Err(self.refuse(format!("git {} failed here", args.join(" "))));
        }
        Ok(output.stdout)
    }

    /// Those of `ids` that neither the project nor this repository has.
    ///
    /// # Errors
    ///
    /// When an id is not an object id, or git fails.
    pub fn missing(&self, ids: &[String]) -> CloudResult<Vec<String>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        if let Some(bad) = ids.iter().find(|id| !is_object_id(id)) {
            return Err(self.refuse(format!("refusing object id {bad:?}")));
        }
        let asked = ids.join("\n") + "\n";
        let answered = self.fed(&["cat-file", "--batch-check"], asked.as_bytes())?;
        Ok(String::from_utf8_lossy(&answered)
            .lines()
            .filter_map(|line| line.strip_suffix(" missing"))
            .map(str::to_string)
            .collect())
    }

    /// Keep `body` as the `kind` object `id`.
    ///
    /// # Errors
    ///
    /// When git gives the object another id: it is not what was asked for.
    pub fn store(&self, id: &str, kind: ObjectKind, body: &[u8]) -> CloudResult<()> {
        let args = ["hash-object", "-w", "-t", kind.name(), "--stdin"];
        let stored = self.fed(&args, body)?;
        if String::from_utf8_lossy(&stored).trim() == id {
            return Ok(());
        }
        Err(self.refuse(format!(
            "the machine's file for object {id} holds another object"
        )))
    }

    /// Point `refs/heads/<branch>` at `head`, which must be a commit
    /// whose history is whole here.
    ///
    /// # Errors
    ///
    /// When a name is unsafe, or an object `head` needs is missing.
    pub fn point(&self, branch: &str, head: &str) -> CloudResult<()> {
        if !crate::workspace::is_branch_name(branch) || !is_object_id(head) {
            return Err(self.refuse(format!("refusing {branch:?} at {head:?}")));
        }
        // Walks every object the commit reaches: a missing one fails it.
        git(
            self.path(),
            &["rev-list", "--objects", "--quiet", head, "--"],
        )
        .map_err(|_| self.refuse(format!("the objects read for {head} are not whole")))?;
        git(
            self.path(),
            &["update-ref", &format!("refs/heads/{branch}"), head],
        )?;
        Ok(())
    }

    /// `tree` without the files whose object is one of `left_out`: the
    /// tree to keep, and the paths of the files it lacks. `tree` itself
    /// when it names none of them.
    ///
    /// # Errors
    ///
    /// When `tree` can't be listed, or a file kept is not here.
    pub fn without(
        &self,
        tree: &str,
        left_out: &HashSet<String>,
    ) -> CloudResult<(String, Vec<String>)> {
        if !is_object_id(tree) {
            return Err(self.refuse(format!("refusing tree {tree:?}")));
        }
        if left_out.is_empty() {
            return Ok((tree.to_string(), Vec::new()));
        }
        let listed = self.fed(&["ls-tree", "-r", "-z", tree], &[])?;
        let mut kept = Vec::with_capacity(listed.len());
        let mut paths = Vec::new();
        for entry in listed.split(|byte| *byte == 0).filter(|e| !e.is_empty()) {
            let tab = entry.iter().position(|byte| *byte == b'\t');
            let (meta, path) = entry.split_at(tab.unwrap_or(entry.len()));
            let id = meta.rsplit(|byte| *byte == b' ').next().unwrap_or_default();
            if left_out.contains(String::from_utf8_lossy(id).as_ref()) {
                let path = path.get(1..).unwrap_or_default();
                paths.push(String::from_utf8_lossy(path).into_owned());
            } else {
                kept.extend_from_slice(entry);
                kept.push(0);
            }
        }
        // `ls-tree`'s own lines are what `--index-info` takes; the index
        // is this repository's, which has no other use for one.
        let index = self.dir.path().join("carried.index");
        let _ = std::fs::remove_file(&index);
        let env = [("GIT_INDEX_FILE", index.as_os_str())];
        self.fed_with(&["update-index", "-z", "--index-info"], &kept, &env)?;
        let written = self.fed_with(&["write-tree"], &[], &env)?;
        Ok((String::from_utf8_lossy(&written).trim().to_string(), paths))
    }

    /// Commit `tree` on `head` and keep the commit at [`CARRIER_REF`],
    /// for the project to fetch both from here.
    ///
    /// # Errors
    ///
    /// When an id is unsafe, or `head` or `tree` is not here.
    pub fn carry(&self, head: &str, tree: &str) -> CloudResult<()> {
        if !is_object_id(head) || !is_object_id(tree) {
            return Err(self.refuse(format!("refusing {tree:?} on {head:?}")));
        }
        let who = std::ffi::OsStr::new("aura");
        let mail = std::ffi::OsStr::new("aura@localhost");
        let env = [
            ("GIT_AUTHOR_NAME", who),
            ("GIT_AUTHOR_EMAIL", mail),
            ("GIT_COMMITTER_NAME", who),
            ("GIT_COMMITTER_EMAIL", mail),
        ];
        let args = ["commit-tree", tree, "-p", head, "-m", "carried work"];
        let made = self.fed_with(&args, &[], &env)?;
        let commit = String::from_utf8_lossy(&made).trim().to_string();
        git(self.path(), &["update-ref", CARRIER_REF, &commit])?;
        Ok(())
    }
}

/// The kind and size a loose object's inflated bytes start with, and
/// where its body starts in them.
fn header(whole: &[u8]) -> Result<(ObjectKind, u64, usize), &'static str> {
    let nul = whole
        .iter()
        .position(|byte| *byte == 0)
        .ok_or("not a git object file")?;
    let header = std::str::from_utf8(&whole[..nul]).map_err(|_| "not a git object file")?;
    let (kind, size) = header.split_once(' ').ok_or("not a git object file")?;
    let kind = match kind {
        "commit" => ObjectKind::Commit,
        "tree" => ObjectKind::Tree,
        "blob" => ObjectKind::Blob,
        _ => return Err("neither a commit, a tree nor a file"),
    };
    let size: u64 = size.parse().map_err(|_| "not a git object file")?;
    Ok((kind, size, nul + 1))
}

/// How much of a loose object file [`peek`] needs at most, whichever zlib
/// git wrote it with. A header is under 40 bytes, but a deflate block may
/// put its code tables first: at most 286 bytes of them, then 40 literals
/// of at most 15 bits, after zlib's own 2 bytes. Classic zlib writes
/// such tables even for a file of one repeated byte, where zlib-ng
/// starts with the literals; a shorter prefix reads as no object at all.
pub const PEEK_BYTES: usize = 512;

/// The kind and inflated size of the loose object file that starts with
/// `start`, read from its first bytes alone; `None` when they are no
/// such file's. `start` is the whole file or its first [`PEEK_BYTES`].
#[must_use]
pub fn peek(start: &[u8]) -> Option<(ObjectKind, u64)> {
    let mut first = [0u8; 40];
    let mut inflated = flate2::read::ZlibDecoder::new(start);
    let mut got = 0;
    // A file cut short still gives its first bytes before it fails.
    while got < first.len() {
        match inflated.read(&mut first[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    let (kind, size, _) = header(&first[..got]).ok()?;
    Some((kind, size))
}

/// The object in the bytes of a loose object file (`raw`): its kind and
/// body, refused when it inflates past `limit` bytes.
///
/// # Errors
///
/// When the bytes are not a loose commit, tree or blob of the size they
/// say.
pub fn inflate(raw: &[u8], limit: u64) -> Result<(ObjectKind, Vec<u8>), &'static str> {
    let mut whole = Vec::new();
    flate2::read::ZlibDecoder::new(raw)
        .take(limit.saturating_add(64))
        .read_to_end(&mut whole)
        .map_err(|_| "not a git object file")?;
    let (kind, size, start) = header(&whole)?;
    if size > limit {
        return Err("larger than an object read from a machine may be");
    }
    let body = whole.split_off(start);
    if body.len() as u64 != size {
        return Err("not the size it says");
    }
    Ok((kind, body))
}

/// The objects the `kind` object `body` names: a commit's tree and
/// parents, a tree's entries (but a submodule's commit, which is not in
/// this repository). Ids are `id_len` hex characters long.
///
/// # Errors
///
/// When `body` can't be read as that kind.
pub fn children(kind: ObjectKind, body: &[u8], id_len: usize) -> Result<Vec<String>, &'static str> {
    match kind {
        ObjectKind::Blob => Ok(Vec::new()),
        ObjectKind::Commit => {
            let text = std::str::from_utf8(body).map_err(|_| "an unreadable commit")?;
            let named = text
                .lines()
                .take_while(|line| !line.is_empty())
                .filter_map(|line| {
                    line.strip_prefix("tree ")
                        .or_else(|| line.strip_prefix("parent "))
                })
                .map(str::to_string)
                .collect::<Vec<_>>();
            if named
                .iter()
                .all(|id| id.len() == id_len && is_object_id(id))
                && !named.is_empty()
            {
                Ok(named)
            } else {
                Err("an unreadable commit")
            }
        }
        ObjectKind::Tree => tree_entries(body, id_len / 2),
    }
}

/// The ids a tree's entries name, each `raw_len` bytes in `body`.
fn tree_entries(mut body: &[u8], raw_len: usize) -> Result<Vec<String>, &'static str> {
    const BROKEN: &str = "an unreadable tree";
    /// A submodule's entry: a commit of another repository.
    const GITLINK: &[u8] = b"160000";
    let mut ids = Vec::new();
    while !body.is_empty() {
        let space = body.iter().position(|b| *b == b' ').ok_or(BROKEN)?;
        let mode = &body[..space];
        let nul = body.iter().position(|b| *b == 0).ok_or(BROKEN)?;
        let rest = body.get(nul + 1..).ok_or(BROKEN)?;
        if nul < space || rest.len() < raw_len {
            return Err(BROKEN);
        }
        let (id, after) = rest.split_at(raw_len);
        if mode != GITLINK {
            ids.push(id.iter().map(|byte| format!("{byte:02x}")).collect());
        }
        body = after;
    }
    Ok(ids)
}

#[cfg(test)]
#[path = "loose_tests.rs"]
mod tests;
