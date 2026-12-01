//! The queue and union files, with real git: a conflict only in the
//! target's union files (named by `.aura/merge-queue.toml`'s `union`) is
//! settled by keeping both sides and lands checked; one marked
//! `merge=union` in `.gitattributes` merges without a conflict at all; a
//! real conflict beside one still goes back to its owner; a union that
//! breaks the build fails the entry instead of landing; and the early
//! probe doesn't report a union-only conflict.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::*;
use aura_exec_merge_queue::conflict_probe::probe;
use aura_exec_merge_queue::{MergeEntry, MergeQueue, MergeRequest, MergeStatus, Origin};
use aura_exec_merge_queue::{Processor, QueueConfig, QueuedPush};
use std::time::Duration;

const LIST: &str = "stores.list";
const BASE: &str = "registry\nsettings\n";

/// `files` written in the agent's clone, one commit each.
fn write_all(world: &World, files: &[(&str, &str)]) {
    for (file, text) in files {
        let path = world.agent.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        commit(&world.agent, file, text);
    }
}

/// Origin's `main` gets `files` on top, as earlier merges would have.
fn main_has(world: &World, files: &[(&str, &str)]) {
    git(&world.agent, &["fetch", "-q", "origin"]);
    git(
        &world.agent,
        &["checkout", "-q", "-B", "seed", "origin/main"],
    );
    write_all(world, files);
    git(&world.agent, &["push", "-q", "origin", "seed:main"]);
}

/// The agent's branch `branch` off origin's `main` with `files`, pushed.
fn pushes(world: &World, branch: &str, files: &[(&str, &str)]) -> MergeRequest {
    git(&world.agent, &["fetch", "-q", "origin"]);
    git(
        &world.agent,
        &["checkout", "-q", "-B", branch, "origin/main"],
    );
    write_all(world, files);
    let head = git(&world.agent, &["rev-parse", "HEAD"]);
    git(&world.agent, &["push", "-q", "origin", branch]);
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head,
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

/// Queue both, made off the same main, and run them in turn; returns the
/// second, finished.
async fn land_both(
    queue: &MergeQueue,
    processor: &Processor,
    first: MergeRequest,
    second: MergeRequest,
) -> MergeEntry {
    queue.enqueue(first).await.unwrap();
    queue.enqueue(second).await.unwrap();
    let first = processor.process_next().await.unwrap().unwrap();
    assert_eq!(first.status, MergeStatus::Merged, "{:?}", first.detail);
    processor.process_next().await.unwrap().unwrap()
}

fn on_main(world: &World, file: &str) -> String {
    git(&world.origin, &["show", &format!("main:{file}")])
}

/// A queue config naming `stores.list` a union file, whose build fails on
/// a conflict marker left in it, so a landing proves the check ran on the
/// resolved commit.
const CONFIG: &str = "target = \"main\"\n\
union = [\"stores.list\"]\n\
build = \"! grep -q '<<<<<<<' stores.list\"\n\
test = \"\"\n";

fn added(line: &str) -> String {
    format!("{BASE}{line}\n")
}

#[tokio::test]
async fn a_conflict_only_in_union_files_is_settled_and_lands_checked() {
    if !has_git() {
        return;
    }
    let world = world();
    main_has(&world, &[(".aura/merge-queue.toml", CONFIG), (LIST, BASE)]);
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    let first = pushes(
        &world,
        "aura/a",
        &[(LIST, &added("alpha")), ("a.rs", "a\n")],
    );
    let second = pushes(&world, "aura/b", &[(LIST, &added("beta")), ("b.rs", "b\n")]);
    let done = land_both(&queue, &processor, first, second).await;
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let detail = done.detail.unwrap_or_default();
    assert!(
        detail.contains("resolved stores.list mechanically") && detail.contains("build passed"),
        "{detail}"
    );
    let list = on_main(&world, LIST);
    assert!(list.contains("alpha") && list.contains("beta"), "{list}");
    assert!(!list.contains("<<<<<<<"), "{list}");
}

#[tokio::test]
async fn a_list_marked_merge_union_in_gitattributes_never_conflicts() {
    if !has_git() {
        return;
    }
    let world = world();
    main_has(
        &world,
        &[
            (".gitattributes", "stores.list merge=union\n"),
            (LIST, BASE),
        ],
    );
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    let first = pushes(&world, "aura/a", &[(LIST, &added("alpha"))]);
    let second = pushes(&world, "aura/b", &[(LIST, &added("beta"))]);
    let done = land_both(&queue, &processor, first, second).await;
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let detail = done.detail.unwrap_or_default();
    assert!(
        !detail.contains("resolved"),
        "git merged it itself: {detail}"
    );
    let list = on_main(&world, LIST);
    assert!(list.contains("alpha") && list.contains("beta"), "{list}");
}

#[tokio::test]
async fn a_real_conflict_beside_a_union_file_goes_back_to_its_owner() {
    if !has_git() {
        return;
    }
    let world = world();
    main_has(
        &world,
        &[
            (".aura/merge-queue.toml", CONFIG),
            (LIST, BASE),
            ("lib.rs", "fn a() {}\n"),
        ],
    );
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    let first = pushes(
        &world,
        "aura/a",
        &[(LIST, &added("alpha")), ("lib.rs", "fn a() { 1 }\n")],
    );
    let second = pushes(
        &world,
        "aura/b",
        &[(LIST, &added("beta")), ("lib.rs", "fn a() { 2 }\n")],
    );
    let done = land_both(&queue, &processor, first, second).await;
    assert_eq!(done.status, MergeStatus::Failed);
    let detail = done.detail.unwrap_or_default();
    assert!(detail.contains("in lib.rs;"), "{detail}");
    assert!(
        detail.contains("stores.list conflicted too"),
        "the union file is named apart: {detail}"
    );
    assert_eq!(
        on_main(&world, "lib.rs"),
        "fn a() { 1 }",
        "main keeps the first"
    );
}

#[tokio::test]
async fn a_union_that_breaks_the_build_fails_the_entry() {
    if !has_git() {
        return;
    }
    let world = world();
    // Both branches edit the same line: a union keeps both versions, and
    // the build, which wants one `registry` line, catches it.
    let config = CONFIG.replace(
        "! grep -q '<<<<<<<' stores.list",
        "test $(grep -c '^registry' stores.list) -eq 1",
    );
    main_has(&world, &[(".aura/merge-queue.toml", &config), (LIST, BASE)]);
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    let first = pushes(&world, "aura/a", &[(LIST, "registry one\nsettings\n")]);
    let second = pushes(&world, "aura/b", &[(LIST, "registry two\nsettings\n")]);
    let done = land_both(&queue, &processor, first, second).await;
    assert_eq!(done.status, MergeStatus::Failed, "{:?}", done.detail);
    assert_eq!(on_main(&world, LIST), "registry one\nsettings");
}

#[tokio::test]
async fn the_probe_does_not_report_a_union_only_conflict() {
    if !has_git() {
        return;
    }
    let world = world();
    main_has(&world, &[(".aura/merge-queue.toml", CONFIG), (LIST, BASE)]);
    let (queue, _processor) = queue(&world, QueueConfig::unchecked("main")).await;
    queue
        .enqueue(pushes(&world, "aura/a", &[(LIST, &added("alpha"))]))
        .await
        .unwrap();
    main_has(&world, &[(LIST, &added("beta"))]);
    let entry = queue.entries().await.remove(0);
    let repo = repo(&world).await;
    let timeout = Duration::from_secs(60);
    assert_eq!(
        probe(&repo, "main", &entry, timeout).await.unwrap(),
        None,
        "the queue settles stores.list itself"
    );
}
