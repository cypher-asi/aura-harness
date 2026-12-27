use super::*;
use std::path::Path;
use std::process::Command;

fn git(top: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(top)
        .args(args)
        .status()
        .unwrap();
    assert!(status.success());
}

fn add_origin(top: &Path) {
    git(
        top,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/example/project.git",
        ],
    );
}

#[tokio::test]
async fn a_fresh_cloud_hub_discovers_the_runner_without_a_desktop_journal_or_push() {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    let paths = RepoPaths::of(dir.path()).await.unwrap();
    assert!(!should_open(&paths, true).await);
    assert!(open_queue(paths.clone(), None, true).await.is_err());
    add_origin(dir.path());
    assert!(!should_open(&paths, false).await);
    assert!(should_open(&paths, true).await);
    assert!(!super::super::has_queue_file(&paths).await);
    let (cloud, forge) = open_queue(paths, None, true).await.unwrap();
    assert!(forge.is_none(), "no desktop forge or scan");
    assert!(cloud.runner.is_some());
    assert!(cloud.queue.processor().await.unwrap().is_none());
}

#[cfg(unix)]
const CHILD: &str = "AURA_TEST_FOLLOWER_INTAKE";

/// Keep the fake gh on a private PATH in a child test process.
#[cfg(unix)]
fn with_fake_gh() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let cli = dir.path().join("gh");
    std::fs::write(&cli, "#!/bin/sh\n: > \"$AURA_TEST_FOLLOWER_INTAKE\"\n").unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = format!(
        "{}:{}",
        dir.path().display(),
        std::env::var("PATH").unwrap()
    );
    let test = format!(
        "{}::follower_admission_never_uses_a_desktop_github_login",
        module_path!().split_once("::").unwrap().1
    );
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &test])
        .env(CHILD, dir.path().join("called"))
        .env("PATH", path)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{stdout}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn follower_admission_never_uses_a_desktop_github_login() {
    use aura_exec_merge_queue::{MergeRequest, Origin, QueuedPush};
    let Some(marker) = std::env::var_os(CHILD) else {
        return with_fake_gh();
    };
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path();
    git(top, &["init", "-q", "-b", "main"]);
    add_origin(top);
    let paths = RepoPaths::of(top).await.unwrap();
    let (cloud, _) = open_queue(paths.clone(), None, true).await.unwrap();
    let request = MergeRequest {
        push: QueuedPush {
            branch: "aura/one".into(),
            head: "1".repeat(40),
            remote: Some("origin".into()),
        },
        origin: Origin::default(),
    };
    let runner = cloud.runner.as_ref().unwrap();
    runner.forward(&cloud.queue, request.clone()).await.unwrap();
    assert_eq!(cloud.queue.entries().await[0].head, request.push.head);
    assert!(!Path::new(&marker).exists());
    // Positive control: regular intake actually consults the fake CLI.
    let desktop = MergeQueue::open(paths, cloud.follower.clone(), Limits::default())
        .await
        .unwrap();
    desktop.enqueue(request).await.unwrap();
    assert!(Path::new(&marker).exists());
}
