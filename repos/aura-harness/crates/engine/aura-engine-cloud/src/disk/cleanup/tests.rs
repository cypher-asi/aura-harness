use std::fs;
use std::path::{Path, PathBuf};

use super::*;

/// A project as agents leave it, in a temp dir of its own: never the
/// run's own `CARGO_TARGET_DIR`.
struct Workspace {
    _dir: tempfile::TempDir,
    root: PathBuf,
    outside: PathBuf,
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("dir");
    fs::write(path, text).expect("write");
}

fn workspace() -> Workspace {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("workspace");
    let outside = dir.path().join("outside");
    write(&root.join("src/main.rs"), "fn main() {}");
    write(&root.join(".git/HEAD"), "ref: refs/heads/main");
    write(&root.join("target/debug/incremental/a/b.o"), "obj");
    write(&root.join("target/release/incremental/c.o"), "obj");
    write(
        &root.join("target/x86_64-unknown-linux-gnu/debug/incremental/d.o"),
        "obj",
    );
    write(&root.join("target/debug/deps/x.rlib"), "rlib");
    write(&outside.join("incremental/keep.o"), "not ours");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("target/linked")).expect("symlink");
    Workspace {
        _dir: dir,
        root,
        outside,
    }
}

impl Workspace {
    fn has(&self, path: &str) -> bool {
        self.root.join(path).exists()
    }

    /// Sources, git and the folder a symlink under `target/` points to
    /// are as written.
    fn assert_untouched(&self) {
        let read = |path: &Path| fs::read_to_string(path).expect("kept");
        assert_eq!(read(&self.root.join("src/main.rs")), "fn main() {}");
        assert_eq!(read(&self.root.join(".git/HEAD")), "ref: refs/heads/main");
        assert_eq!(read(&self.outside.join("incremental/keep.o")), "not ours");
    }
}

#[cfg(unix)]
#[test]
fn the_script_clears_incremental_caches_and_never_sources_or_git() {
    let ws = workspace();
    let script = cleanup_script(Some(ws.root.to_str().expect("utf-8"))).expect("script");
    let out = std::process::Command::new("sh")
        .args(["-c", &script])
        .output()
        .expect("sh");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let freed = parse_cleanup(&String::from_utf8_lossy(&out.stdout)).expect("its numbers");
    assert!(freed.total > 0, "df was read");
    assert!(!ws.has("target/debug/incremental"));
    assert!(!ws.has("target/release/incremental"));
    assert!(!ws.has("target/x86_64-unknown-linux-gnu/debug/incremental"));
    ws.assert_untouched();
}

/// A runner's folders as its checks leave them, in a temp dir of its own.
fn runner_home() -> Workspace {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("aura-queue");
    let outside = dir.path().join("outside");
    write(&root.join("ab/repo/src/main.rs"), "fn main() {}");
    write(&root.join("ab/repo/.git/HEAD"), "ref: refs/heads/main");
    write(&root.join("ab/repo/target/cloud-dev/aura"), "binary");
    write(
        &root.join("ab/work/repo-1a2b/cargo-target/debug/incremental/a.o"),
        "obj",
    );
    write(
        &root.join("ab/work/repo-1a2b/cargo-target/debug/deps/x.rlib"),
        "rlib",
    );
    write(
        &root.join("ab/work/repo-1a2b/cargo-target-preship-1/debug/deps/y.rlib"),
        "rlib",
    );
    write(
        &root.join("ab/work/repo-1a2b/worktree/Cargo.toml"),
        "[package]",
    );
    write(
        &root.join("cd/work/repo-3c4d/cargo-target/release/incremental/b.o"),
        "obj",
    );
    write(&outside.join("debug/incremental/keep.o"), "not ours");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("cd/work/repo-3c4d/cargo-target-linked"))
        .expect("symlink");
    Workspace {
        _dir: dir,
        root,
        outside,
    }
}

/// Runs `script`; what it freed.
fn run(script: &str) -> Freed {
    let out = std::process::Command::new("sh")
        .args(["-c", script])
        .output()
        .expect("sh");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    parse_cleanup(&String::from_utf8_lossy(&out.stdout)).expect("its numbers")
}

#[cfg(unix)]
#[test]
fn a_full_runner_disk_loses_its_check_caches_and_nothing_else() {
    let home = runner_home();
    let root = home.root.to_str().expect("utf-8");
    let freed = run(&runner_cleanup_at(root, root, 0).expect("script"));
    assert!(freed.total > 0, "df was read");
    for cache in [
        "ab/repo/target",
        "ab/work/repo-1a2b/cargo-target",
        "ab/work/repo-1a2b/cargo-target-preship-1",
        "cd/work/repo-3c4d/cargo-target",
    ] {
        assert!(!home.has(cache), "{cache} is left");
    }
    let read = |path: &str| fs::read_to_string(home.root.join(path)).expect("kept");
    assert_eq!(read("ab/repo/src/main.rs"), "fn main() {}");
    assert_eq!(read("ab/repo/.git/HEAD"), "ref: refs/heads/main");
    assert_eq!(read("ab/work/repo-1a2b/worktree/Cargo.toml"), "[package]");
    assert_eq!(
        fs::read_to_string(home.outside.join("debug/incremental/keep.o")).expect("kept"),
        "not ours"
    );
}

#[test]
fn a_runner_disk_with_room_keeps_its_caches() {
    let home = runner_home();
    let root = home.root.to_str().expect("utf-8");
    run(&runner_cleanup_at(root, root, 101).expect("script"));
    assert!(home.has("ab/work/repo-1a2b/cargo-target/debug/incremental/a.o"));
    assert!(home.has("ab/repo/target/cloud-dev/aura"));
    assert_eq!(runner_cleanup_script("/aura'queue"), None);
    assert_eq!(runner_cleanup_script("aura-queue"), None);
    let missing = home.root.join("missing");
    let none = run(&runner_cleanup_script(missing.to_str().expect("utf-8")).expect("script"));
    assert_eq!(none.total, 0);
}

#[test]
fn a_path_it_cannot_quote_is_refused_and_no_workspace_cleans_nothing() {
    assert_eq!(cleanup_script(Some("/work'space")), None);
    assert_eq!(cleanup_script(Some("workspace")), None);
    let script = cleanup_script(None).expect("script");
    let out = std::process::Command::new("sh")
        .args(["-c", &script])
        .env_remove("AURA_WORKSPACE")
        .output()
        .expect("sh");
    let freed = parse_cleanup(&String::from_utf8_lossy(&out.stdout)).expect("numbers");
    assert_eq!(freed.freed, 0);
}

#[test]
fn its_answer_is_read_and_said() {
    let freed = parse_cleanup("noise\n1024 4096 8192\n").expect("numbers");
    assert_eq!(
        freed,
        Freed {
            freed: 3072 * 1024,
            free: 4096 * 1024,
            total: 8192 * 1024,
        }
    );
    assert_eq!(parse_cleanup("1024 \n"), None);
    let gib = 1024 * 1024 * 1024;
    let note = Freed {
        freed: 41 * gib,
        free: 52 * gib,
        total: 98 * gib,
    }
    .note();
    assert_eq!(
        note,
        "Freed 41.0 GiB of build files (target/); 52.0 GiB free of 98.0 GiB now."
    );
}

#[test]
fn a_full_disk_is_told_by_enospc_or_by_the_nodes_refusal() {
    assert!(is_disk_full(
        "Failed to record user prompt: IO error: No space left on device (os error 28)"
    ));
    let refused = super::super::check(96, 100)
        .expect_err("refused")
        .to_string();
    assert!(is_disk_full(&refused), "{refused}");
    assert!(!is_disk_full("API error (status 503)"));
}
