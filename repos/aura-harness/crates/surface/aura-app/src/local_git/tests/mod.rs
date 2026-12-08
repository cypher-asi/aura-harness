//! The local git agent against real repos: an origin, the user's clone
//! of it, and a seed clone that lands work on origin as the merge queue
//! would.

mod parse;
mod repair_repos;
mod review_repos;
mod stash_repos;
mod sweep_repos;
mod sync_repos;

use super::observe::Repo;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

/// An origin, the user's clone and the clone that lands work.
pub(crate) struct World {
    _dir: TempDir,
    pub(crate) clone: PathBuf,
    pub(crate) seed: PathBuf,
    /// Origin's only branch, the target
    pub(crate) target: String,
}

impl World {
    /// The user's clone as the agent sees it.
    pub(crate) fn repo(&self) -> Repo {
        Repo {
            top: self.clone.clone(),
            target: self.target.clone(),
        }
    }

    /// Land a commit writing `text` to `file` on origin's target.
    pub(crate) fn land(&self, file: &str, text: &str) -> String {
        write(&self.seed, file, text);
        git(&self.seed, &["add", "-A"]);
        git(&self.seed, &["commit", "-qm", &format!("land {file}")]);
        git(&self.seed, &["push", "-q", "origin", &self.target]);
        git(&self.seed, &["rev-parse", "HEAD"])
    }

    /// Push a branch `name` off origin's main with a commit writing
    /// `file`, as a member's ship does.
    pub(crate) fn push_branch(&self, name: &str, file: &str) -> String {
        git(&self.seed, &["switch", "-q", "-c", name]);
        write(&self.seed, file, "member work\n");
        git(&self.seed, &["add", "-A"]);
        git(&self.seed, &["commit", "-qm", &format!("work on {name}")]);
        git(&self.seed, &["push", "-q", "origin", name]);
        let tip = git(&self.seed, &["rev-parse", "HEAD"]);
        git(&self.seed, &["switch", "-q", &self.target]);
        tip
    }

    /// Commit `text` to `file` in the user's clone.
    pub(crate) fn commit_locally(&self, file: &str, text: &str) -> String {
        write(&self.clone, file, text);
        git(&self.clone, &["add", "-A"]);
        git(&self.clone, &["commit", "-qm", "local work"]);
        git(&self.clone, &["rev-parse", "HEAD"])
    }

    /// The tip of `reference` in the user's clone.
    pub(crate) fn tip(&self, reference: &str) -> String {
        git(&self.clone, &["rev-parse", reference])
    }

    /// The branch the user's clone has checked out.
    pub(crate) fn head_branch(&self) -> String {
        git(&self.clone, &["rev-parse", "--abbrev-ref", "HEAD"])
    }
}

/// A fresh world: origin with one commit on main (`a.txt`), cloned.
pub(crate) fn world() -> World {
    world_on("main")
}

/// [`world`] with `target` as origin's only branch.
pub(crate) fn world_on(target: &str) -> World {
    let dir = tempfile::tempdir().unwrap();
    let origin = dir.path().join("origin.git");
    let seed = dir.path().join("seed");
    let clone = dir.path().join("clone");
    git(
        dir.path(),
        &["init", "-q", "--bare", "-b", target, path(&origin)],
    );
    git(dir.path(), &["clone", "-q", path(&origin), path(&seed)]);
    git(&seed, &["switch", "-q", "-c", target]);
    write(&seed, "a.txt", "one\n");
    git(&seed, &["add", "-A"]);
    git(&seed, &["commit", "-qm", "first"]);
    git(&seed, &["push", "-q", "-u", "origin", target]);
    git(dir.path(), &["clone", "-q", path(&origin), path(&clone)]);
    World {
        _dir: dir,
        clone,
        seed,
        target: target.to_string(),
    }
}

fn path(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Write `text` to `file` under `dir`.
pub(crate) fn write(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).unwrap();
}

/// What `file` under `dir` holds.
pub(crate) fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap()
}

/// Run `git <args>` in `dir` as a test's own setup; panics on failure.
pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}
