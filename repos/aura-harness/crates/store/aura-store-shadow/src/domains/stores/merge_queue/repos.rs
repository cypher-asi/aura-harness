//! The repos whose merge queues the copy reads: the common git dir of
//! each folder the registry knows, found by reading `.git` on disk.
//!
//! No git process runs: the queue crate asks git (`rev-parse
//! --git-common-dir`), but it sits in the exec layer, above this one, and
//! a domain's listing only reads files. The two agree on the layouts aura
//! makes: a repo's own `.git` directory, and a worktree's `.git` file
//! naming its git dir, whose `commondir` names the shared one.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// The file of a worktree's git dir that names the repo's common dir.
const COMMONDIR: &str = "commondir";
/// What a worktree's `.git` file starts with.
const GITDIR_PREFIX: &str = "gitdir:";

/// The canonical common git dirs of `folders`, each once, in order. A
/// folder outside any repo, or gone, is passed over.
pub(super) fn common_dirs<'a>(folders: impl IntoIterator<Item = &'a Path>) -> Vec<PathBuf> {
    let found: BTreeSet<PathBuf> = folders.into_iter().filter_map(common_dir).collect();
    found.into_iter().collect()
}

/// The canonical common git dir of the repo `folder` is in.
pub(super) fn common_dir(folder: &Path) -> Option<PathBuf> {
    let dot_git = folder
        .ancestors()
        .map(|dir| dir.join(".git"))
        .find(|candidate| candidate.exists())?;
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else {
        linked_git_dir(&dot_git)?
    };
    let common = match fs::read_to_string(git_dir.join(COMMONDIR)) {
        Ok(text) => resolve(&git_dir, text.trim()),
        Err(_) => git_dir,
    };
    common.canonicalize().ok().filter(|dir| dir.is_dir())
}

/// The git dir a `.git` file names (`gitdir: <path>`), relative to the
/// folder the file is in.
fn linked_git_dir(dot_git: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(dot_git).ok()?;
    let named = text.trim().strip_prefix(GITDIR_PREFIX)?.trim();
    if named.is_empty() {
        return None;
    }
    Some(resolve(dot_git.parent()?, named))
}

/// `path` as git reads it: absolute, or relative to `base`.
fn resolve(base: &Path, path: &str) -> PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}
