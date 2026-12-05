//! A local channel member's repo, branch and folder, read from git's own
//! files, for the CHANNELS card of agents at work (`workspaces`), and a
//! channel project's GitHub repo for its INFO (`project_repos`).
//!
//! No git process runs: this is a display read, done for every member
//! each time the channels list is sent, so it stays off invariant §1's
//! git executor. It follows the layouts git makes, as
//! `aura-store-shadow`'s `repos.rs` does: a repo's own `.git` directory,
//! and a linked worktree's `.git` file naming its git dir
//! (`gitdir: <path>`), whose `commondir` names the shared one. The branch
//! is `HEAD`'s `ref: refs/heads/<branch>` (none when detached); the repo
//! is `origin`'s GitHub `owner/name` from the common dir's `config`,
//! else the main checkout's folder name. Anything unreadable is left
//! out rather than failing.

use aura_exec_merge_queue::forge::RepoSlug;
use aura_ui::workspace::WorkspaceView;
use std::fs;
use std::path::{Path, PathBuf};

/// What a worktree's `.git` file starts with.
const GITDIR_PREFIX: &str = "gitdir:";
/// What `HEAD` holds while a branch is checked out.
const BRANCH_REF: &str = "ref: refs/heads/";

/// Where `folder`'s agent works: its repo and branch when `folder` is in
/// a repo, and `folder` itself.
pub(super) fn local_workspace(folder: &Path) -> WorkspaceView {
    let folder_text = Some(folder.display().to_string());
    let Some((top, git_dir)) = find_git_dir(folder) else {
        return WorkspaceView {
            folder: folder_text,
            ..WorkspaceView::default()
        };
    };
    let common = common_dir(&git_dir);
    WorkspaceView {
        repo: origin_slug(&common).or_else(|| checkout_name(&common, &top)),
        branch: branch(&git_dir),
        folder: folder_text,
    }
}

/// The GitHub repo `folder` is a checkout of, as `owner/name`, from its
/// `origin` remote; none when it is in no repo, the repo has no
/// `origin`, or that is not on github.com.
pub(super) fn github_repo(folder: &Path) -> Option<String> {
    let (_, git_dir) = find_git_dir(folder)?;
    origin_slug(&common_dir(&git_dir))
}

/// The top of the checkout `folder` is in, and its git dir.
fn find_git_dir(folder: &Path) -> Option<(PathBuf, PathBuf)> {
    let top = folder
        .ancestors()
        .find(|dir| dir.join(".git").exists())?
        .to_path_buf();
    let dot_git = top.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else {
        linked_git_dir(&dot_git)?
    };
    Some((top, git_dir))
}

/// The git dir a `.git` file names, relative to the folder it is in.
fn linked_git_dir(dot_git: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(dot_git).ok()?;
    let named = text.trim().strip_prefix(GITDIR_PREFIX)?.trim();
    if named.is_empty() {
        return None;
    }
    Some(resolve(dot_git.parent()?, named))
}

/// The repo's common git dir: the one `git_dir`'s `commondir` names, or
/// `git_dir` itself.
fn common_dir(git_dir: &Path) -> PathBuf {
    let common = match fs::read_to_string(git_dir.join("commondir")) {
        Ok(text) if !text.trim().is_empty() => resolve(git_dir, text.trim()),
        _ => git_dir.to_path_buf(),
    };
    // `../..` is resolved, so the common dir's own name (`.git`) shows.
    common.canonicalize().unwrap_or(common)
}

/// The branch `HEAD` names; none when it is detached or unreadable.
fn branch(git_dir: &Path) -> Option<String> {
    let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let name = head.trim().strip_prefix(BRANCH_REF)?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// `origin`'s GitHub repo as `owner/name`, from the common dir's config.
fn origin_slug(common: &Path) -> Option<String> {
    let config = fs::read_to_string(common.join("config")).ok()?;
    let url = origin_url(&config)?;
    RepoSlug::from_remote_url(&url).map(|slug| slug.to_string())
}

/// The `url` of `[remote "origin"]` in a git config.
fn origin_url(config: &str) -> Option<String> {
    let mut in_origin = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            in_origin = line.replace(' ', "") == "[remote\"origin\"]";
            continue;
        }
        if !in_origin {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "url" {
            return Some(value.trim().to_owned());
        }
    }
    None
}

/// The main checkout's folder name: the folder holding the common dir
/// when that is a `.git`, else `top`'s (a bare repo's own name).
fn checkout_name(common: &Path, top: &Path) -> Option<String> {
    let main = if common.file_name().is_some_and(|name| name == ".git") {
        common.parent()?
    } else {
        top
    };
    main.file_name()
        .map(|name| name.to_string_lossy().into_owned())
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A main checkout `aura-harness` under `root` on `branch`, its
    /// `origin` at `url` when given.
    fn checkout(root: &Path, branch: &str, url: Option<&str>) -> PathBuf {
        let top = root.join("aura-harness");
        let git = top.join(".git");
        fs::create_dir_all(&git).unwrap();
        fs::write(git.join("HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
        let mut config = "[core]\n\tbare = false\n".to_owned();
        if let Some(url) = url {
            config.push_str(&format!(
                "[remote \"origin\"]\n\turl = {url}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n"
            ));
        }
        fs::write(git.join("config"), config).unwrap();
        top
    }

    #[test]
    fn a_checkout_reads_its_github_repo_and_branch() {
        let root = tempfile::tempdir().unwrap();
        let top = checkout(
            root.path(),
            "main",
            Some("https://github.com/cypher-asi/aura-harness.git"),
        );
        let folder = top.join("repos/aura-harness");
        fs::create_dir_all(&folder).unwrap();
        let view = local_workspace(&folder);
        assert_eq!(view.repo.as_deref(), Some("cypher-asi/aura-harness"));
        assert_eq!(view.branch.as_deref(), Some("main"));
        assert_eq!(view.folder, Some(folder.display().to_string()));
    }

    #[test]
    fn a_linked_worktree_follows_its_relative_gitdir_and_commondir() {
        let root = tempfile::tempdir().unwrap();
        let top = checkout(
            root.path(),
            "main",
            Some("git@github.com:cypher-asi/aura-harness.git"),
        );
        let admin = top.join(".git/worktrees/m1");
        fs::create_dir_all(&admin).unwrap();
        fs::write(admin.join("HEAD"), "ref: refs/heads/aura/m1-rus431\n").unwrap();
        fs::write(admin.join("commondir"), "../..\n").unwrap();
        let worktree = root.path().join("worktrees/m1");
        fs::create_dir_all(&worktree).unwrap();
        fs::write(
            worktree.join(".git"),
            "gitdir: ../../aura-harness/.git/worktrees/m1\n",
        )
        .unwrap();
        let view = local_workspace(&worktree);
        assert_eq!(view.repo.as_deref(), Some("cypher-asi/aura-harness"));
        assert_eq!(view.branch.as_deref(), Some("aura/m1-rus431"));
    }

    #[test]
    fn a_detached_head_has_no_branch() {
        let root = tempfile::tempdir().unwrap();
        let top = checkout(root.path(), "main", None);
        fs::write(
            top.join(".git/HEAD"),
            "0123456789abcdef0123456789abcdef01234567\n",
        )
        .unwrap();
        assert_eq!(local_workspace(&top).branch, None);
    }

    #[test]
    fn a_repo_without_a_github_origin_goes_by_its_checkouts_name() {
        let root = tempfile::tempdir().unwrap();
        for url in [None, Some("https://gitlab.com/o/r.git")] {
            let top = checkout(root.path(), "dev", url);
            assert_eq!(local_workspace(&top).repo.as_deref(), Some("aura-harness"));
        }
    }

    #[test]
    fn a_folder_in_no_repo_has_only_its_folder() {
        let root = tempfile::tempdir().unwrap();
        let view = local_workspace(root.path());
        assert_eq!(view.repo, None);
        assert_eq!(view.branch, None);
        assert_eq!(view.folder, Some(root.path().display().to_string()));
    }

    #[test]
    fn a_projects_github_repo_comes_from_its_origin_in_any_form() {
        let cases = [
            (Some("https://github.com/o/r.git"), Some("o/r")),
            (Some("git@github.com:o/r.git"), Some("o/r")),
            (Some("ssh://git@github.com/o/r"), Some("o/r")),
            (Some("https://token@github.com/o/r"), Some("o/r")),
            (Some("https://gitlab.com/o/r.git"), None),
            (Some("git@bitbucket.org:o/r.git"), None),
            (None, None),
        ];
        for (url, slug) in cases {
            let root = tempfile::tempdir().unwrap();
            let top = checkout(root.path(), "main", url);
            let sub = top.join("crates/x");
            fs::create_dir_all(&sub).unwrap();
            assert_eq!(github_repo(&top).as_deref(), slug, "{url:?}");
            assert_eq!(github_repo(&sub).as_deref(), slug, "{url:?} below the top");
        }
    }

    #[test]
    fn a_folder_in_no_repo_has_no_github_repo() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(github_repo(root.path()), None);
        assert_eq!(github_repo(&root.path().join("missing")), None);
    }

    #[test]
    fn origin_url_is_read_from_its_own_section_only() {
        let config = "[remote \"upstream\"]\n\turl = https://github.com/a/b\n\
                      [remote \"origin\"]\n\tfetch = x\n\turl = https://github.com/c/d\n";
        assert_eq!(
            origin_url(config).as_deref(),
            Some("https://github.com/c/d")
        );
        assert_eq!(origin_url("[core]\n\turl = nope\n"), None);
    }
}
