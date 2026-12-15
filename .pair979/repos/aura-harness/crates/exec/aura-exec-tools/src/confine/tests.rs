use super::*;
use std::process::Command;

fn sh(workspace: &Path, script: &str) -> bool {
    let workspace = workspace.to_path_buf();
    let script = script.to_string();
    run_confined(&workspace.clone(), None, move || {
        Ok(Command::new("sh")
            .args(["-c", &script])
            .current_dir(&workspace)
            .status()
            .map_err(|e| ToolError::CommandFailed(e.to_string()))?
            .success())
    })
    .unwrap()
}

#[test]
fn confined_commands_write_only_inside_the_workspace() {
    if !supported() {
        eprintln!("Landlock unsupported here; skipping");
        return;
    }
    let Some(parent) = crate::confine_test::unwritable_parent() else {
        eprintln!("no folder outside the writable roots here; skipping");
        return;
    };
    let workspace = parent.path().join("ws");
    std::fs::create_dir(&workspace).unwrap();

    assert!(sh(
        &workspace,
        "echo hi > inside.txt && mkdir sub && rm inside.txt"
    ));
    assert!(!sh(&workspace, "echo hi > ../outside.txt"));
    assert!(!parent.path().join("outside.txt").exists());
    assert!(!sh(&workspace, "mkdir ../escaped"));
    assert!(sh(
        &workspace,
        "cat /etc/hostname >/dev/null || cat /etc/os-release >/dev/null"
    ));
    assert!(sh(&workspace, "echo ok > /dev/null"));
}

#[test]
fn the_harness_thread_stays_unconfined() {
    if !supported() {
        return;
    }
    let Some(parent) = crate::confine_test::unwritable_parent() else {
        eprintln!("no folder outside the writable roots here; skipping");
        return;
    };
    let workspace = parent.path().join("ws");
    std::fs::create_dir(&workspace).unwrap();
    assert!(!sh(&workspace, "touch ../outside"));
    std::fs::write(parent.path().join("outside"), "harness").unwrap();
}

#[test]
fn writable_roots_start_with_the_workspace() {
    let roots = writable_roots(Path::new("/w"), None);
    assert_eq!(roots[0], PathBuf::from("/w"));
    assert!(roots.contains(&PathBuf::from("/dev/null")));
}

#[test]
fn writable_roots_include_the_configured_cargo_target_dir() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::create_dir(repo.path().join(".cargo")).unwrap();
    std::fs::write(
        repo.path().join(".cargo/config.toml"),
        "[build]\ntarget-dir = \"../shared-target\"\n",
    )
    .unwrap();
    let workspace = repo.path().join("crates/app");
    std::fs::create_dir_all(&workspace).unwrap();

    let roots = writable_roots(&workspace, None);
    assert!(roots.contains(&repo.path().join("../shared-target")));
}

/// A workspace whose Cargo config names a target folder outside it,
/// with the folder that target resolves to.
fn workspace_with_target_dir() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let repo = tempfile::tempdir().unwrap();
    std::fs::create_dir(repo.path().join(".cargo")).unwrap();
    std::fs::write(
        repo.path().join(".cargo/config.toml"),
        "[build]\ntarget-dir = \"../shared-target\"\n",
    )
    .unwrap();
    let target = repo.path().join("../shared-target");
    let workspace = repo.path().to_path_buf();
    (repo, workspace, target)
}

/// The roots as computed before scratch folders existed.
fn roots_without_scratch_support(workspace: &Path) -> Vec<PathBuf> {
    let mut roots = vec![
        workspace.to_path_buf(),
        std::env::temp_dir(),
        PathBuf::from("/tmp"),
        PathBuf::from("/var/tmp"),
    ];
    roots.extend(WRITABLE_DEVICES.iter().map(PathBuf::from));
    roots.push(PathBuf::from("/dev/shm"));
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        roots.extend(HOME_CACHES.iter().map(|dir| home.join(dir)));
    }
    roots.extend(
        CACHE_VARS
            .iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from),
    );
    roots.extend(cargo_target_dirs(workspace));
    if let Some(extra) = std::env::var_os(WRITABLE_PATHS_VAR) {
        roots.extend(std::env::split_paths(&extra).filter(|p| !p.as_os_str().is_empty()));
    }
    roots
}

#[test]
fn confine_roots_with_a_scratch_replace_the_shared_temp_and_build_folders() {
    let (_repo, workspace, target) = workspace_with_target_dir();
    let scratch_parent = tempfile::tempdir().unwrap();
    let scratch = RunScratch::new(scratch_parent.path().join("a-1.tmp"));

    let roots = writable_roots(&workspace, Some(&scratch));

    assert_eq!(roots[0], workspace);
    assert!(roots.contains(&scratch.dir().to_path_buf()));
    for shared in ["/tmp", "/var/tmp"] {
        assert!(!roots.contains(&PathBuf::from(shared)), "{shared}");
    }
    assert!(
        roots.contains(&PathBuf::from("/dev/shm")),
        "shared memory can't be redirected, so it stays writable"
    );
    assert!(!roots.contains(&std::env::temp_dir()));
    assert!(!roots.contains(&target), "{target:?}");
    if let Some(home) = home_dir() {
        assert!(!roots.contains(&home.join(".cache")));
        assert!(!roots.contains(&home.join(".cargo")));
    }
    assert!(roots.contains(&PathBuf::from("/dev/null")));
    assert!(roots.contains(&PathBuf::from("/dev/pts")));
}

#[test]
fn confine_roots_with_a_scratch_keep_the_cargo_download_caches() {
    let (_repo, workspace, _target) = workspace_with_target_dir();
    let scratch = RunScratch::new(workspace.join("scratch"));
    let roots = writable_roots(&workspace, Some(&scratch));
    if let Some(cargo_home) = tool_home("CARGO_HOME", ".cargo") {
        for entry in CARGO_HOME_SHARED {
            assert!(roots.contains(&cargo_home.join(entry)), "{entry}");
        }
    }
    if let Some(rustup_home) = tool_home("RUSTUP_HOME", ".rustup") {
        assert!(roots.contains(&rustup_home));
    }
}

#[test]
fn confine_roots_without_a_scratch_are_unchanged() {
    let (_repo, workspace, target) = workspace_with_target_dir();

    let mut roots = writable_roots(&workspace, None);
    let mut before = roots_without_scratch_support(&workspace);

    assert_eq!(roots[0], workspace);
    for shared in ["/tmp", "/var/tmp", "/dev/shm"] {
        assert!(roots.contains(&PathBuf::from(shared)), "{shared}");
    }
    assert!(roots.contains(&target));
    roots.sort();
    before.sort();
    assert_eq!(roots, before);
}

#[test]
fn confined_commands_with_a_scratch_write_there_but_not_in_tmp() {
    if !supported() {
        return;
    }
    let Some(parent) = crate::confine_test::unwritable_parent() else {
        eprintln!("no folder outside the writable roots here; skipping");
        return;
    };
    let workspace = parent.path().join("ws");
    std::fs::create_dir(&workspace).unwrap();
    let scratch = RunScratch::new(parent.path().join("ws.tmp"));
    scratch.create().unwrap();
    let in_tmp = PathBuf::from("/tmp").join(format!(
        "aura-confine-scratch-{}",
        parent.path().file_name().unwrap().to_string_lossy()
    ));
    let script = format!(
        "touch {}/tmp/made && ! touch {}",
        scratch.dir().display(),
        in_tmp.display()
    );

    let ws = workspace.clone();
    let ok = run_confined(&workspace, Some(&scratch), move || {
        Ok(Command::new("sh")
            .args(["-c", &script])
            .current_dir(&ws)
            .status()
            .map_err(|e| ToolError::CommandFailed(e.to_string()))?
            .success())
    })
    .unwrap();

    let leaked = in_tmp.exists();
    let _ = std::fs::remove_file(&in_tmp);
    assert!(ok);
    assert!(!leaked);
    assert!(scratch.dir().join("tmp/made").exists());
}

/// `git <args>` in `dir`, which must succeed.
fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repo with one commit at `<parent>/repo` and a linked worktree of it
/// at `<parent>/wt`; returns the repo and the worktree.
fn repo_with_worktree(parent: &Path) -> (PathBuf, PathBuf) {
    let repo = parent.join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("README"), "hi\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "first"]);
    let worktree = parent.join("wt");
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "aura/m",
            worktree.to_str().unwrap(),
        ],
    );
    (repo, worktree)
}

#[test]
fn a_linked_worktrees_git_dirs_are_writable_roots() {
    let parent = tempfile::tempdir().unwrap();
    let (repo, worktree) = repo_with_worktree(parent.path());
    let common = std::fs::canonicalize(repo.join(".git")).unwrap();
    let own = common.join("worktrees").join("wt");

    for workspace in [worktree.clone(), worktree.join("sub")] {
        std::fs::create_dir_all(&workspace).unwrap();
        let roots = writable_roots(&workspace, None);
        assert!(roots.contains(&own), "{roots:?}");
        assert!(roots.contains(&common), "{roots:?}");
    }
    // A main checkout's `.git` is inside its workspace: nothing is added.
    let roots = writable_roots(&repo, None);
    assert!(!roots.contains(&common), "{roots:?}");
}

#[test]
fn a_forged_git_file_grants_nothing() {
    let parent = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let target = elsewhere.path().join("worktrees").join("x");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("commondir"), "../..\n").unwrap();
    let workspace = parent.path().join("ws");
    std::fs::create_dir(&workspace).unwrap();
    std::fs::write(
        workspace.join(".git"),
        format!("gitdir: {}\n", target.display()),
    )
    .unwrap();
    // No `gitdir` file pointing back at this `.git`: not a worktree.
    let roots = writable_roots(&workspace, None);
    let common = std::fs::canonicalize(elsewhere.path()).unwrap();
    assert!(!roots.contains(&common), "{roots:?}");
    assert!(!roots.contains(&std::fs::canonicalize(&target).unwrap()));
}

#[test]
fn confined_git_commits_in_a_linked_worktree() {
    if !supported() {
        return;
    }
    let Some(parent) = crate::confine_test::unwritable_parent() else {
        eprintln!("no folder outside the writable roots here; skipping");
        return;
    };
    let (_repo, worktree) = repo_with_worktree(parent.path());
    assert!(sh(
        &worktree,
        "echo mine > mine.txt && git add -A && \
         git -c user.name=t -c user.email=t@t commit -qm mine"
    ));
}
