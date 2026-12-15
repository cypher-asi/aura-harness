//! A runner killed in the middle of git work, with a ref still locked: the
//! next runner on the same disk clears the lock and lands the entry,
//! charged only the crash's attempt.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::runner::{main_tests_with, start, wait_for};
use crate::support::*;
use std::path::PathBuf;
use std::time::Duration;

/// A `reference-transaction` hook in `world`'s hub that, while `armed`
/// exists, stops a transaction on `refs/aura-queue/entry` once its locks
/// are taken: it touches `reached`, then waits for `release` (20 s at
/// most, so the hook left behind by the kill always ends).
struct Trap {
    armed: PathBuf,
    reached: PathBuf,
    release: PathBuf,
}

fn trap_entry_fetch(world: &World) -> Trap {
    let root = world.root.path();
    let trap = Trap {
        armed: root.join("armed"),
        reached: root.join("reached"),
        release: root.join("release"),
    };
    let hook = world.hub.join(".git/hooks/reference-transaction");
    let script = format!(
        "#!/bin/sh\n\
         [ \"$1\" = prepared ] || exit 0\n\
         [ -f \"{armed}\" ] || exit 0\n\
         grep -q ' refs/aura-queue/entry$' || exit 0\n\
         touch \"{reached}\"\n\
         i=0\n\
         while [ ! -f \"{release}\" ] && [ $i -lt 400 ]; do sleep 0.05; i=$((i+1)); done\n\
         exit 0\n",
        armed = trap.armed.display(),
        reached = trap.reached.display(),
        release = trap.release.display(),
    );
    std::fs::write(&hook, script).unwrap();
    let mut permissions = std::fs::metadata(&hook).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    std::fs::set_permissions(&hook, permissions).unwrap();
    std::fs::write(&trap.armed, "").unwrap();
    trap
}

async fn wait_for_file(path: &std::path::Path) {
    for _ in 0..1200 {
        if path.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{} never appeared", path.display());
}

#[tokio::test]
async fn a_runner_killed_mid_fetch_leaves_a_lock_the_next_one_clears() {
    if !has_git() {
        return;
    }
    let world = world();
    git(
        &world.origin,
        &["config", "core.logAllRefUpdates", "always"],
    );
    main_tests_with(&world, "true");
    let before = origin_main(&world);
    let trap = trap_entry_fetch(&world);
    let runner = start(&world).await;
    runner
        .enqueue(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();

    // The machine dies while the fetch holds the entry ref's lock.
    wait_for_file(&trap.reached).await;
    runner.abort().await;
    let lock = world.hub.join(".git/refs/aura-queue/entry.lock");
    assert!(lock.exists(), "the killed fetch left its lock");
    std::fs::remove_file(&trap.armed).unwrap();

    let runner = start(&world).await;
    let attempts = wait_for(&runner, "aura/a", MergeStatus::Merged).await;
    runner.stop().await;
    std::fs::write(&trap.release, "").unwrap();

    assert_eq!(
        attempts, 2,
        "the crash's attempt and the landing's, no more"
    );
    assert!(!lock.exists());
    let moves = git(&world.origin, &["reflog", "show", "--format=%H", "main"]);
    assert_eq!(moves.lines().take_while(|sha| *sha != before).count(), 1);
}
