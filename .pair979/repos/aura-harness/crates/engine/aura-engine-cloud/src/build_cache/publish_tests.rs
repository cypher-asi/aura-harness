use std::path::Path;
use std::time::Duration;

use super::*;
use crate::build_cache::jail::Jail;
use crate::test_git::git as run_git;

/// A repo on `main` whose config names `cloud_build` (when `publishes`)
/// and whose build script runs `script`, cloned where a runner keeps its
/// clone; the runner's spec.
pub(super) fn runner_repo(top: &Path, publishes: bool, script: &str) -> RunnerSpec {
    let origin = top.join("origin");
    std::fs::create_dir_all(origin.join("proj/scripts")).unwrap_or_else(|e| panic!("{e}"));
    std::fs::create_dir_all(origin.join(".aura")).unwrap_or_else(|e| panic!("{e}"));
    let config = if publishes {
        "target = \"main\"\ncloud_build = \"proj\"\n"
    } else {
        "target = \"main\"\n"
    };
    std::fs::write(origin.join(CONFIG_PATH), config).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(origin.join("proj").join(SCRIPT), script).unwrap_or_else(|e| panic!("{e}"));
    run_git(&origin, &["init", "-q"]);
    run_git(&origin, &["add", "."]);
    run_git(&origin, &["commit", "-qm", "first"]);
    let queue = top.join("queue");
    std::fs::create_dir_all(&queue).unwrap_or_else(|e| panic!("{e}"));
    let repo = queue.join("repo");
    run_git(
        &queue,
        &["clone", "-q", &origin.display().to_string(), "repo"],
    );
    RunnerSpec {
        repository_id: None,
        repo,
        work: queue.join("work"),
        remote: "origin".into(),
        owner: "runner:test".into(),
        checks: aura_exec_merge_queue::runner::CheckConfinement::Jail,
    }
}

/// The unconfined jail of a test under `top`: the same scripts and
/// environment as the sandbox, as this user.
pub(super) fn jail(top: &Path) -> Jail {
    Jail::unconfined(&top.join("jail"))
}

/// Writes the commit it was built from as the build.
pub(super) const BUILDS: &str = "printf 'aura %s' \"$AURA_GIT_SHA\" > \"$AURA_CLOUD_BINARY_OUT\"\n";

fn tip(spec: &RunnerSpec) -> String {
    let out = crate::test_git::command()
        .arg("-C")
        .arg(&spec.repo)
        .args(["rev-parse", "origin/main"])
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[tokio::test]
async fn a_new_tip_is_built_and_kept_once() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = runner_repo(top.path(), true, BUILDS);
    let commit = tip(&spec);
    let publisher = Publisher::open(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    let Tick::Published(record) = publisher.tick().await else {
        panic!("not published");
    };
    assert_eq!(record.commit, commit);
    assert_eq!(record.dir, "proj");
    let built = format!("aura {}", &commit[..12]);
    assert_eq!(record.build, crate::fleet::build_digest(built.as_bytes()));
    let store = publisher.store();
    assert_eq!(store.get(&record.build), Some(record.clone()));
    assert!(store.packed_path(&record.build).is_file());
    assert_eq!(store.index().building, None);
    assert_eq!(
        store.dir(),
        top.path().join("queue/builds"),
        "next to the clone"
    );
    assert_eq!(publisher.tick().await, Tick::Idle, "once per tip");
    let again = Publisher::open(publisher.spec().clone(), jail(top.path()))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.tick().await, Tick::Idle, "a kept build isn't rebuilt");
}

#[tokio::test]
async fn a_repo_that_names_no_cloud_build_publishes_nothing() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = runner_repo(top.path(), false, BUILDS);
    let publisher = Publisher::open(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(publisher.tick().await, Tick::NotPublished);
    assert!(publisher.store().index().builds.is_empty());
}

#[tokio::test]
async fn a_failed_build_is_reported_and_not_tried_again() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = runner_repo(top.path(), true, "echo 'error: linker failed'\nexit 3\n");
    let publisher = Publisher::open(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(publisher.tick().await, Tick::Failed(_)));
    assert_eq!(publisher.tick().await, Tick::Idle);
    let store = publisher.store();
    assert!(store.index().builds.is_empty());
    assert_eq!(store.index().building, None);
    let log = std::fs::read_to_string(store.dir().join("build.log")).unwrap_or_default();
    assert!(log.contains("linker failed"), "{log}");
}

#[tokio::test]
async fn a_build_past_its_limit_is_stopped() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = runner_repo(top.path(), true, "sleep 30\n");
    let publisher = Publisher::open(spec, jail(top.path()))
        .unwrap_or_else(|e| panic!("{e}"))
        .with_timeout(Duration::from_millis(300));
    assert!(
        matches!(publisher.tick().await, Tick::Failed(why) if why.contains("longer than")),
        "stopped"
    );
}

#[tokio::test]
async fn a_runner_without_its_clone_is_idle() {
    let top = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let spec = RunnerSpec {
        repository_id: None,
        repo: top.path().join("missing/repo"),
        work: top.path().join("missing/work"),
        remote: "origin".into(),
        owner: "runner:test".into(),
        checks: aura_exec_merge_queue::runner::CheckConfinement::Jail,
    };
    let publisher = Publisher::open(spec, jail(top.path())).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(publisher.tick().await, Tick::Idle);
}
