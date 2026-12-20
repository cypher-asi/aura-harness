//! Checkpoints against a real `git` and bare remotes in temp dirs.

use super::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

mod carried;
mod history;
mod remote;
mod restore;
mod snapshot;
mod tool;

/// The member the tests checkpoint for.
pub(super) const MEMBER: &str = "ab12cd34ab12cd34ab12cd34ab12cd34ab12cd34ab12cd34ab12cd34ab12cd34";

pub(super) fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// `git <args>` in `dir`, which must succeed; its stdout, trimmed.
pub(super) fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        // Git must never find a checkout around the temp dir.
        .env("GIT_CEILING_DIRECTORIES", std::env::temp_dir())
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?} in {}: {out:?}",
        dir.display()
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A bare `origin` with `main` holding a README, a tracked `lib.rs` and a
/// `.gitignore`.
pub(super) struct Fixture {
    dir: TempDir,
    pub(super) origin: PathBuf,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let origin = dir.path().join("origin.git");
        git(
            dir.path(),
            &[
                "init",
                "-q",
                "--bare",
                "-b",
                "main",
                origin.to_str().unwrap(),
            ],
        );
        let fixture = Self { dir, origin };
        let seed = fixture.clone_as("seed");
        write(&seed, "README.md", "hello\n");
        write(&seed, "lib.rs", "fn main() {}\n");
        write(&seed, ".gitignore", "target/\n*.log\n");
        commit_all(&seed, "seed");
        git(&seed, &["push", "-q", "origin", "main"]);
        fixture
    }

    /// A fresh clone of `origin` named `name`, on `main`.
    pub(super) fn clone_as(&self, name: &str) -> PathBuf {
        let origin = self.origin.to_str().unwrap();
        git(self.dir.path(), &["clone", "-q", origin, name]);
        let repo = self.dir.path().join(name);
        git(&repo, &["config", "user.email", "t@example.com"]);
        git(&repo, &["config", "user.name", "Test"]);
        repo
    }
}

pub(super) fn write(repo: &Path, path: &str, text: &str) {
    let path = repo.join(path);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(path, text).unwrap();
}

pub(super) fn read(repo: &Path, path: &str) -> String {
    std::fs::read_to_string(repo.join(path)).unwrap()
}

pub(super) fn commit_all(repo: &Path, message: &str) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", message]);
}

/// A request for [`MEMBER`] at `now_ms`, with no waits between retries.
pub(super) fn request(now_ms: u64) -> CheckpointRequest {
    CheckpointRequest {
        member: MEMBER.to_string(),
        max_bytes: DEFAULT_MAX_BYTES,
        backoff: Vec::new(),
        now_ms,
    }
}

/// The files of commit `sha`'s tree in `repo`.
pub(super) fn files_in(repo: &Path, sha: &str) -> Vec<String> {
    git(repo, &["ls-tree", "-r", "--name-only", sha])
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn a_report_round_trips_through_its_line() {
    let saved = Report::Saved(Saved {
        sha: "abc".into(),
        flagged: vec!["keys.txt".into()],
        ..Saved::default()
    });
    let stdout = format!("noise\n{}\n", saved.line());
    assert_eq!(Report::parse(&stdout), Some(saved));
    let failed = Report::Failed(Failed::new(FailKind::Auth, "denied"));
    assert_eq!(Report::parse(&failed.line()), Some(failed));
    assert_eq!(Report::parse("nothing here"), None);
}

#[test]
fn member_ids_and_refs_are_checked() {
    assert!(is_member_id(MEMBER));
    assert!(!is_member_id(""));
    assert!(!is_member_id("../x"));
    assert_eq!(wip_ref("ab", "aura/x-1"), "refs/aura/wip/ab/aura/x-1");
    let masked = Failed::new(
        FailKind::Auth,
        "https://x-access-token:SECRET@github.com/o/r",
    );
    assert!(!masked.message.contains("SECRET"), "{}", masked.message);
}
