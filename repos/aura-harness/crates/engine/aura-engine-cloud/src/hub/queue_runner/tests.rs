use super::*;

#[tokio::test(start_paused = true)]
async fn a_start_that_never_ends_fails_as_a_timeout() {
    let hung = std::future::pending::<CloudResult<()>>();
    let ended = within(START_TIMEOUT, "queue runner start", hung).await;
    assert!(
        matches!(ended, Err(CloudError::Timeout { op: "queue runner start", after }) if after == START_TIMEOUT),
        "{ended:?}"
    );
    let quick = within(START_TIMEOUT, "queue runner start", async { Ok(7) }).await;
    assert_eq!(quick.ok(), Some(7));
}

#[test]
fn a_machine_with_an_engine_installs_none() {
    assert!(ENGINE_SCRIPT.starts_with(
        "set -e; if command -v docker >/dev/null 2>&1 || command -v podman >/dev/null 2>&1; then exit 0; fi;"
    ));
    assert!(ENGINE_SCRIPT.contains("docker.io"));
}

#[test]
fn the_runner_clone_is_fetched_when_it_is_there() {
    let script = clone_script(
        "https://github.com/o/r.git",
        "/home/boxd/aura-queue/ab/repo",
        "master",
    )
    .unwrap();
    assert!(script.ends_with("cd '/home/boxd/aura-queue/ab/repo'; git config aura.target 'master'"));
    assert!(script.contains("if [ -d '/home/boxd/aura-queue/ab/repo/.git' ]"));
    assert!(script.contains("fetch --prune origin"));
    assert!(
        script.contains("git clone 'https://github.com/o/r.git' '/home/boxd/aura-queue/ab/repo'")
    );
}
