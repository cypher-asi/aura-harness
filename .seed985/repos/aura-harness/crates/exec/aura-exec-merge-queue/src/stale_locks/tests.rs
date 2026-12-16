#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::procs::{is_live_git, state_of, Process};
use super::*;
use std::io::{BufRead as _, Write as _};

/// A repo's common dir laid out with locks in every place the scopes
/// tell apart, and the queue's worktree linked to it.
struct Layout {
    _dir: tempfile::TempDir,
    repo: RepoPaths,
}

const QUEUE_LOCKS: [&str; 3] = [
    "refs/aura-queue/entry.lock",
    "logs/refs/aura-queue/entry.lock",
    "worktrees/worktree/index.lock",
];
const CLONE_LOCKS: [&str; 6] = [
    "index.lock",
    "packed-refs.lock",
    "refs/heads/main.lock",
    "logs/HEAD.lock",
    "objects/info/commit-graph.lock",
    "objects/pack/pack-1.idx.lock",
];
/// Never removed: the queue's own held lock, and files that aren't locks.
const KEPT: [&str; 3] = ["aura/merge-queue.lock", "refs/heads/main", "HEAD"];

fn layout() -> Layout {
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path().join("repo");
    let common = top.join(".git");
    let repo = RepoPaths::new(top, common.clone(), &dir.path().join("work"));
    for file in QUEUE_LOCKS.iter().chain(&CLONE_LOCKS).chain(&KEPT) {
        let path = common.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "x").unwrap();
    }
    let worktree = repo.worktree();
    std::fs::create_dir_all(&worktree).unwrap();
    let admin = common.join("worktrees/worktree");
    std::fs::write(
        worktree.join(".git"),
        format!("gitdir: {}\n", admin.display()),
    )
    .unwrap();
    Layout { _dir: dir, repo }
}

fn listed(layout: &Layout, scope: LockScope) -> Vec<String> {
    let common = &layout.repo.common;
    candidates(&layout.repo, scope)
        .into_iter()
        .map(|c| {
            let path = c.path.strip_prefix(common).unwrap();
            path.to_string_lossy().into_owned()
        })
        .collect()
}

fn sorted(files: &[&str]) -> Vec<String> {
    let mut files: Vec<String> = files.iter().map(|f| (*f).to_string()).collect();
    files.sort();
    files
}

#[test]
fn the_queue_scope_lists_only_the_queue_s_own_locks() {
    let layout = layout();
    assert_eq!(listed(&layout, LockScope::QueueOwned), sorted(&QUEUE_LOCKS));
}

#[test]
fn the_clone_scope_lists_every_git_lock_but_the_queue_s_own_files() {
    let layout = layout();
    let all: Vec<&str> = QUEUE_LOCKS.iter().chain(&CLONE_LOCKS).copied().collect();
    assert_eq!(listed(&layout, LockScope::WholeClone), sorted(&all));
}

#[test]
fn a_worktree_link_outside_the_common_dir_is_not_followed() {
    let layout = layout();
    let elsewhere = layout.repo.work().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("index.lock"), "x").unwrap();
    std::fs::write(
        layout.repo.worktree().join(".git"),
        format!("gitdir: {}\n", elsewhere.display()),
    )
    .unwrap();
    assert_eq!(
        listed(&layout, LockScope::QueueOwned),
        sorted(&QUEUE_LOCKS[..2])
    );
}

#[cfg(unix)]
#[test]
fn a_symlinked_lock_or_folder_is_never_followed() {
    let layout = layout();
    let outside = layout.repo.work().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("theirs.lock"), "x").unwrap();
    let queue_refs = layout.repo.common.join("refs/aura-queue");
    std::os::unix::fs::symlink(&outside, queue_refs.join("linked")).unwrap();
    std::os::unix::fs::symlink(outside.join("theirs.lock"), queue_refs.join("l.lock")).unwrap();
    assert_eq!(listed(&layout, LockScope::QueueOwned), sorted(&QUEUE_LOCKS));
}

#[test]
fn only_locks_unchanged_since_they_were_listed_are_removed() {
    let layout = layout();
    let found = candidates(&layout.repo, LockScope::QueueOwned);
    let retaken = layout.repo.common.join(QUEUE_LOCKS[0]);
    let later = SystemTime::now() + Duration::from_secs(5);
    let file = std::fs::File::options().write(true).open(&retaken).unwrap();
    file.set_modified(later).unwrap();
    drop(file);

    let removed = remove_unchanged(&found);
    assert_eq!(removed.len(), QUEUE_LOCKS.len() - 1);
    assert!(!removed.contains(&retaken));
    assert!(
        retaken.exists(),
        "a lock taken again after the listing stays"
    );
}

#[tokio::test]
async fn clear_removes_the_scope_s_locks_and_keeps_the_rest() {
    if !cfg!(target_os = "linux") {
        return;
    }
    let layout = layout();
    let cleared = clear(&layout.repo, LockScope::WholeClone, Duration::ZERO).await;
    let Cleanup::Cleared(removed) = cleared else {
        panic!("{cleared:?}");
    };
    assert_eq!(removed.len(), QUEUE_LOCKS.len() + CLONE_LOCKS.len());
    for file in KEPT {
        assert!(layout.repo.common.join(file).exists(), "{file}");
    }
    let again = clear(&layout.repo, LockScope::WholeClone, Duration::ZERO).await;
    assert_eq!(again, Cleanup::Cleared(Vec::new()));
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_git_at_work_in_the_repo_keeps_its_locks_until_it_ends() {
    let has_git = std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success());
    if !has_git {
        return;
    }
    let layout = layout();
    // `git hash-object --stdin-paths` hashes each path it reads and waits
    // on its open input, in the repo. Its first hash shows it runs as
    // git: `spawn` returns before the kernel names the new process, and
    // a scan in that gap would rightly not count it as git at work.
    let mut git = std::process::Command::new("git")
        .args(["hash-object", "--stdin-paths"])
        .current_dir(&layout.repo.top)
        .env("GIT_FLUSH", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = git.stdin.take().unwrap();
    let mut output = std::io::BufReader::new(git.stdout.take().unwrap());
    let some_file = layout.repo.common.join(KEPT[2]);
    writeln!(input, "{}", some_file.display()).unwrap();
    let mut hash = String::new();
    output.read_line(&mut hash).unwrap();
    assert_eq!(hash.trim().len(), 40, "{hash:?}");

    let busy = clear(&layout.repo, LockScope::QueueOwned, Duration::ZERO).await;
    assert_eq!(busy, Cleanup::Busy { pid: git.id() });
    let lock = layout.repo.common.join(QUEUE_LOCKS[0]);
    assert!(lock.exists());

    drop(input);
    git.wait().unwrap();
    let cleared = clear(&layout.repo, LockScope::QueueOwned, Duration::ZERO).await;
    assert!(matches!(cleared, Cleanup::Cleared(ref removed) if removed.contains(&lock)));
    assert!(!lock.exists());
}

#[test]
fn live_git_is_git_by_name_not_a_zombie_and_in_the_repo() {
    let roots = [PathBuf::from("/r/repo"), PathBuf::from("/w/work")];
    let cases = [
        ("git", 'S', "/r/repo", true),
        ("git", 'R', "/r/repo/sub", true),
        ("git-remote-http", 'S', "/w/work/worktree", true),
        ("git", 'Z', "/r/repo", false),
        ("sh", 'S', "/r/repo", false),
        ("cargo", 'R', "/w/work", false),
        ("git", 'S', "/r/repository", false),
        ("git", 'S', "/elsewhere", false),
    ];
    for (comm, state, cwd, expected) in cases {
        let process = Process {
            comm,
            state,
            cwd: Path::new(cwd),
        };
        assert_eq!(is_live_git(&process, &roots), expected, "{process:?}");
    }
}

#[test]
fn the_state_is_read_after_the_name_whatever_it_holds() {
    assert_eq!(state_of("42 (git) S 1 42"), Some('S'));
    assert_eq!(state_of("42 (a) (b) Z 1"), Some('Z'));
    assert_eq!(state_of("garbage"), None);
}
