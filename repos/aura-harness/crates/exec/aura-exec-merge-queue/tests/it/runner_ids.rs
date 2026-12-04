//! Only the runner hands out entry ids: one starting on an empty disk
//! counts on past every id the target's history names, and each merge
//! commit it lands names its entry in a trailer, so a landing on the
//! target always matches an entry.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::runner_link::{runner_merged, start_runner};
use crate::support;

use support::*;

#[tokio::test]
async fn a_runner_on_an_empty_disk_counts_past_the_targets_ids_and_names_its_landing() {
    if !has_git() {
        return;
    }
    let world = world();
    let request = agent_pushes(&world, "aura/new-rus9", "n.txt", "n\n");
    // Main moves on after the branch left it, with an earlier landing.
    git(&world.agent, &["checkout", "-q", "main"]);
    git(
        &world.agent,
        &[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "Merge aura/old (q41) through the merge queue",
        ],
    );
    git(&world.agent, &["push", "-q", "origin", "main"]);

    let runner = start_runner(&world).await;
    let answer = runner.enqueue(request.clone()).await.unwrap();
    assert_eq!(answer.id.as_str(), "q42", "never an id main has");
    runner_merged(&runner, "aura/new-rus9").await;

    let landed = git(&world.origin, &["log", "-1", "--format=%B", "main"]);
    assert!(
        landed.starts_with("Merge aura/new-rus9 (q42) through the merge queue"),
        "{landed}"
    );
    let trailer = format!("Aura-Queue-Entry: q42 aura/new-rus9 {}", request.push.head);
    assert!(landed.lines().any(|line| line == trailer), "{landed}");
    runner.stop().await;

    // Started again on another empty disk, it counts past its own landing.
    std::fs::remove_dir_all(world.root.path().join("runner-work")).unwrap();
    let again = start_runner(&world).await;
    let next = agent_pushes(&world, "aura/next-rus9", "m.txt", "m\n");
    assert_eq!(again.enqueue(next).await.unwrap().id.as_str(), "q43");
    again.stop().await;
}
