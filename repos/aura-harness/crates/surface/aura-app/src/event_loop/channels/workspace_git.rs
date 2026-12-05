//! A local member's repo, branch and folder, read from git's own files
//! (no git process): `.git` (a folder, or a file naming the worktree's
//! git folder), its `HEAD`, and the `origin` remote in the common
//! `config`.
//!
//! The repo is `owner/name` when `origin` is on GitHub, else the name of
//! the main checkout's folder. A detached or unreadable `HEAD` gives no
//! branch. A folder outside any repo gives the folder alone.
//!
//! Lives outside `workspaces/`, which the repo's `.gitignore` leaves out.

use aura_engine_cloud::github::RepoRef;
use aura_ui::workspace::WorkspaceView;
use std::path::{Path, PathBuf};

/// Where `folder` works: its repo, branch and the folder itself.
pub(super) fn local_workspace(folder: &Path) -> WorkspaceView {
    let mut view = WorkspaceView {
        folder: Some(folder.display().to_string()),
        ..WorkspaceView::default()
    };
    let Some(git_dir) = git_dir_of(folder) else {
        return view;
    };
    view.branch = branch_of(&git_dir);
    let common = common_dir(&git_dir);
    view.repo = origin_of(&common)
        .and_then(|url| RepoRef::from_remote(&url))
        .map(|repo| repo.full_name())
        .or_else(|| checkout_name(&common, folder));
    view
}

/// The git folder of the checkout at `folder`: `.git` itself, or the
/// folder a worktree's `.git` file names (`gitdir: …`).
fn git_dir_of(folder: &Path) -> Option<PathBuf> {
    let dot_git = folder.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let named = text.lines().find_map(|line| line.strip_prefix("gitdir:"))?;
    let named = Path::new(named.trim());
    Some(if named.is_absolute() {
        named.to_path_buf()
    } else {
        folder.join(named)
    })
}

/// The branch `HEAD` is on, when it is on one.
fn branch_of(git_dir: &Path) -> Option<String> {
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let branch = head.trim().strip_prefix("ref: refs/heads/")?.trim();
    (!branch.is_empty()).then(|| branch.to_owned())
}

/// The git folder shared by every worktree: the one `commondir` names,
/// else `git_dir` itself.
fn common_dir(git_dir: &Path) -> PathBuf {
    match std::fs::read_to_string(git_dir.join("commondir")) {
        Ok(text) if !text.trim().is_empty() => {
            let named = Path::new(text.trim());
            if named.is_absolute() {
                named.to_path_buf()
            } else {
                git_dir.join(named)
            }
        }
        _ => git_dir.to_path_buf(),
    }
}

/// The url of the `origin` remote in `common`'s `config`.
fn origin_of(common: &Path) -> Option<String> {
    let config = std::fs::read_to_string(common.join("config")).ok()?;
    let mut in_origin = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            in_origin = line.replace(' ', "") == "[remote\"origin\"]";
            continue;
        }
        if !in_origin {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "url" {
                return Some(value.trim().to_owned());
            }
        }
    }
    None
}

/// The main checkout's folder name: the folder holding `common` when it
/// is a `.git` folder, else `folder`'s own name.
fn checkout_name(common: &Path, folder: &Path) -> Option<String> {
    let common = common
        .canonicalize()
        .unwrap_or_else(|_| common.to_path_buf());
    let main = if common.file_name().is_some_and(|name| name == ".git") {
        common.parent().map(Path::to_path_buf)
    } else {
        None
    };
    main.as_deref()
        .unwrap_or(folder)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_checkout_on_github_gives_its_repo_and_branch() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("aura-harness");
        write(&repo.join(".git/HEAD"), "ref: refs/heads/main\n");
        write(
            &repo.join(".git/config"),
            "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = git@github.com:cypher-asi/aura-harness.git\n",
        );
        let view = local_workspace(&repo);
        assert_eq!(view.repo.as_deref(), Some("cypher-asi/aura-harness"));
        assert_eq!(view.branch.as_deref(), Some("main"));
        assert_eq!(view.folder, Some(repo.display().to_string()));
    }

    #[test]
    fn a_worktree_reads_its_branch_and_the_main_checkouts_name() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("zode");
        let tree = dir.path().join("trees/rus1");
        let git = main.join(".git/worktrees/rus1");
        write(&main.join(".git/config"), "[core]\n\tbare = false\n");
        write(&git.join("HEAD"), "ref: refs/heads/aura/x-rus1\n");
        write(&git.join("commondir"), "../..\n");
        write(&tree.join(".git"), &format!("gitdir: {}\n", git.display()));
        let view = local_workspace(&tree);
        assert_eq!(view.branch.as_deref(), Some("aura/x-rus1"));
        assert_eq!(view.repo.as_deref(), Some("zode"));
    }

    #[test]
    fn a_detached_head_or_no_repo_gives_what_is_known() {
        let dir = tempfile::tempdir().unwrap();
        let detached = dir.path().join("d");
        write(&detached.join(".git/HEAD"), "0123456789abcdef\n");
        assert_eq!(local_workspace(&detached).branch, None);
        let plain = dir.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        let view = local_workspace(&plain);
        assert_eq!((view.repo, view.branch), (None, None));
        assert!(view.folder.is_some());
    }
}
