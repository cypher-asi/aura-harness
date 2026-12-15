//! A member placed on a fresh machine mid-task (a coordinator's
//! `cloud_replace`, a retried or restarted start) keeps its branch.
//!
//! Its branch name stays the same for the whole task, and the machine's
//! branch script used to start that name afresh at `origin`'s main every
//! time: the commits the member had pushed were still on `origin`, but
//! gone from its checkout. Real repositories here: a hub with a bare
//! `origin` standing in for GitHub, and machines made from its snapshot
//! by the scripts machines run.

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use aura_engine_cloud::delta;
use aura_engine_cloud::workspace::{self, BranchStart};

/// The member's branch.
const BRANCH: &str = "aura/reviewer-re36";
/// What the hub gives a machine as `origin`; each machine's config sends
/// it to the bare repository instead.
const GITHUB: &str = "https://github.com/acme/app.git";

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(dir: &Path, file: &str, text: &str) -> String {
    std::fs::write(dir.join(file), text).expect("write");
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", file]);
    git(dir, &["rev-parse", "HEAD"])
}

/// Run a machine script in `workspace` with `/tmp/` pointing at `root`.
fn sh(root: &Path, workspace: &Path, script: &str) -> String {
    let out = Command::new("sh")
        .arg("-c")
        .arg(script.replace("/tmp/", &format!("{}/", root.display())))
        .env("AURA_WORKSPACE", workspace)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("sh");
    assert!(
        out.status.success(),
        "{script}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

struct World {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    hub: PathBuf,
    origin: PathBuf,
}

/// A hub with one commit on `main`, pushed to a bare `origin`.
fn world() -> World {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().to_path_buf();
    let hub = root.join("hub");
    let origin = root.join("origin.git");
    std::fs::create_dir(&hub).expect("mkdir");
    git(&root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    git(&hub, &["init", "-q", "-b", "main"]);
    git(
        &hub,
        &["remote", "add", "origin", &origin.display().to_string()],
    );
    commit(&hub, "a.rs", "one\n");
    git(&hub, &["push", "-q", "-u", "origin", "main"]);
    World {
        _tmp: tmp,
        root,
        hub,
        origin,
    }
}

impl World {
    /// A fresh machine at `name`, built from the hub's snapshot, and the
    /// member placed on it as the hub places it. Returns the machine and
    /// the branch script's output.
    fn place(&self, name: &str, clean: bool) -> (PathBuf, String) {
        let machine = self.root.join(name);
        let history = delta::bundle_head(&self.hub).expect("bundle");
        std::fs::write(self.root.join("aura-project.bundle"), &history.bytes).expect("write");
        let snapshot = workspace::clone_snapshot(&history.commit, history.upstream.as_deref())
            .expect("script");
        sh(&self.root, &machine, &snapshot);
        let to_origin = format!("url.{}.insteadOf", self.origin.display());
        git(&machine, &["config", &to_origin, GITHUB]);
        let start = BranchStart {
            branch: BRANCH,
            head: &history.commit,
            target: "main",
            remote_url: Some(GITHUB),
            bundle: false,
            delta: false,
            clean,
        };
        let script = workspace::start_branch(&start).expect("script");
        let out = sh(&self.root, &machine, &script);
        (machine, out)
    }

    /// The member's work on `machine`, pushed to its branch on `origin`.
    fn push_work(&self, machine: &Path, file: &str, text: &str) -> String {
        let tip = commit(machine, file, text);
        let origin = self.origin.display().to_string();
        git(
            machine,
            &["push", "-q", &origin, &format!("HEAD:refs/heads/{BRANCH}")],
        );
        tip
    }

    /// Another agent's work lands on `origin`'s main, and the hub has it.
    fn land_on_main(&self, file: &str, text: &str) -> String {
        let landed = commit(&self.hub, file, text);
        git(&self.hub, &["push", "-q", "origin", "main"]);
        landed
    }
}

fn check_placed_again_keeps_the_pushed_branch(clean: bool) {
    let w = world();
    let (first, out) = w.place("machine-1", clean);
    assert_eq!(git(&first, &["branch", "--show-current"]), BRANCH);
    assert_eq!(workspace::parse_resumed(&out), None, "a new branch: {out}");

    let mine = w.push_work(&first, "mine.rs", "the member's work\n");
    let landed = w.land_on_main("landed.rs", "landed by the queue\n");

    // The machine is replaced: a fresh one, the same member and branch.
    let (second, out) = w.place("machine-2", clean);
    assert_eq!(git(&second, &["branch", "--show-current"]), BRANCH);
    git(&second, &["merge-base", "--is-ancestor", &mine, "HEAD"]);
    git(&second, &["merge-base", "--is-ancestor", &landed, "HEAD"]);
    assert!(second.join("mine.rs").exists(), "the member's work is back");
    assert!(second.join("landed.rs").exists(), "main is merged on top");
    let resumed = workspace::parse_resumed(&out).unwrap_or_default();
    assert!(
        resumed.starts_with(&format!("origin/{BRANCH} at ")),
        "{out}"
    );
    let pulled = workspace::parse_pulled(&out).unwrap_or_default();
    assert!(pulled.starts_with("merged origin/main"), "{out}");
}

#[test]
fn a_member_placed_again_keeps_its_pushed_branch() {
    check_placed_again_keeps_the_pushed_branch(true);
}

#[test]
fn an_agent_placed_again_without_a_clean_start_keeps_its_pushed_branch() {
    check_placed_again_keeps_the_pushed_branch(false);
}

#[test]
fn a_resumed_branch_that_conflicts_with_main_stays_as_pushed() {
    let w = world();
    let (first, _) = w.place("machine-1", true);
    let mine = w.push_work(&first, "a.rs", "the member's\n");
    w.land_on_main("a.rs", "the queue's\n");

    let (second, out) = w.place("machine-2", true);
    assert_eq!(git(&second, &["branch", "--show-current"]), BRANCH);
    assert_eq!(git(&second, &["rev-parse", "HEAD"]), mine);
    assert!(!second.join(".git/MERGE_HEAD").exists());
    assert_eq!(git(&second, &["status", "--porcelain"]), "");
    let pulled = workspace::parse_pulled(&out).unwrap_or_default();
    assert!(
        pulled.starts_with("skipped: origin/main does not merge cleanly"),
        "{out}"
    );
}
