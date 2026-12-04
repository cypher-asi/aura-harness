//! Merge lanes on a bare origin: a push lands on the lane its files are
//! under, the lane's tip lands on main, an idle lane is brought up to
//! main, and a lane whose tip breaks main is rebuilt so only the entry at
//! fault fails.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::runner::{spec, wait_for};
use crate::support;

use aura_exec_merge_queue::lanes::{LaneHost, LaneHostSpec, Topology};
use aura_exec_merge_queue::lease::LeaseTimes;
use aura_exec_merge_queue::runner::QueueRunner;
use aura_exec_merge_queue::EntryId;
use support::*;

const LANES: &str = "\
[[lane]]
name = \"a\"
paths = [\"a-\"]

[[lane]]
name = \"b\"
paths = [\"b-\"]
";

/// Main gets a queue config testing with `test`, and the two lanes.
fn main_with_lanes(world: &World, test: &str) {
    let agent = &world.agent;
    git(agent, &["checkout", "-q", "-B", "setup", "origin/main"]);
    std::fs::create_dir_all(agent.join(".aura")).unwrap();
    std::fs::write(agent.join(".aura/merge-lanes.toml"), LANES).unwrap();
    commit(
        agent,
        ".aura/merge-queue.toml",
        &format!("test = '{test}'\n"),
    );
    git(agent, &["push", "-q", "origin", "setup:main"]);
    git(agent, &["fetch", "-q", "origin"]);
}

fn origin_tip(world: &World, branch: &str) -> String {
    git(&world.origin, &["rev-parse", branch])
}

fn on_main(world: &World, head: &str) -> bool {
    Command::new("git")
        .args(["merge-base", "--is-ancestor", head, "main"])
        .current_dir(&world.origin)
        .status()
        .unwrap()
        .success()
}

#[tokio::test]
async fn a_push_lands_on_its_lane_and_the_lanes_tip_on_main() {
    if !has_git() {
        return;
    }
    let world = world();
    main_with_lanes(&world, "true");
    let runner = QueueRunner::start(spec(&world), None, LeaseTimes::default())
        .await
        .unwrap();
    let lanes = runner.lanes().expect("main names lanes").clone();
    assert_eq!(origin_tip(&world, "aura-lane/a"), origin_main(&world));

    let push = agent_pushes(&world, "aura/one-ABC1", "a-one.txt", "1\n");
    let head = push.push.head.clone();
    runner.enqueue(push).await.unwrap();
    wait_for(&runner, "aura/one-ABC1", MergeStatus::Merged).await;
    let on_a = lanes.lane_queue("a").unwrap().entries().await;
    assert!(
        on_a.iter().any(|entry| entry.head == head),
        "it went to lane a"
    );
    assert!(!on_main(&world, &head), "a lane's landing is not main's");

    lanes.feed_once().await.unwrap();
    wait_for(&runner, "aura-lane/a", MergeStatus::Merged).await;
    assert!(on_main(&world, &head));
    lanes.feed_once().await.unwrap();
    assert_eq!(
        origin_tip(&world, "aura-lane/b"),
        origin_main(&world),
        "the idle lane b is brought up to main"
    );

    let page = runner.page(100).await;
    let mut ids: Vec<&EntryId> = page.entries.iter().map(|entry| &entry.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), page.entries.len(), "one id names one entry");
    runner.stop().await;
}

/// The leader's queue and its lanes, nothing running until stepped.
async fn hosted(world: &World) -> (LaneHost, Processor) {
    let (leader, processor) = queue(world, QueueConfig::unchecked("main")).await;
    let top = leader.repo().top.clone();
    let topology = Topology::read(&top, "origin", "main", std::time::Duration::from_secs(30))
        .await
        .unwrap()
        .unwrap();
    let spec = LaneHostSpec {
        top,
        work: world.root.path().join("work"),
        remote: "origin".to_string(),
        owner: "leader:test".to_string(),
        target: "main".to_string(),
        times: LeaseTimes::default(),
    };
    let host = LaneHost::open(spec, topology, leader).await.unwrap();
    (host, processor)
}

async fn step(host: &LaneHost, lane: &str) -> Option<aura_exec_merge_queue::MergeEntry> {
    let queue = host.lane_queue(lane).unwrap();
    let processor = queue.processor().await.unwrap().unwrap();
    processor.process_next().await.unwrap()
}

/// Steps the leader's queue once, expecting `branch` to end as `status`.
async fn lands(leader: &Processor, branch: &str, status: MergeStatus) {
    let entry = leader.process_next().await.unwrap().unwrap();
    assert_eq!((entry.branch.as_str(), entry.status), (branch, status));
}

#[tokio::test]
async fn a_lane_whose_tip_breaks_main_is_rebuilt_and_only_its_culprit_fails() {
    if !has_git() {
        return;
    }
    let world = world();
    main_with_lanes(&world, "test ! -f a-bad || test ! -f b-bad");
    let (host, leader) = hosted(&world).await;
    for (branch, file) in [
        ("aura/abad-ABC1", "a-bad"),
        ("aura/bbad-ABC2", "b-bad"),
        ("aura/bok-ABC3", "b-ok"),
    ] {
        let (lane, _) = host
            .route(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
        assert_eq!(lane, &file[..1], "{file} goes to its lane");
    }
    step(&host, "a").await.unwrap();
    for _ in 0..2 {
        assert_eq!(step(&host, "b").await.unwrap().status, MergeStatus::Merged);
    }

    host.feed_once().await.unwrap();
    lands(&leader, "aura-lane/a", MergeStatus::Merged).await;
    lands(&leader, "aura-lane/b", MergeStatus::Failed).await;

    let report = host.feed_once().await.unwrap();
    let (lane, back) = &report.rebuilt[0];
    assert_eq!(
        (lane.as_str(), back.len()),
        ("b", 2),
        "both of b's entries go back"
    );
    assert_eq!(origin_tip(&world, "aura-lane/b"), origin_main(&world));
    let culprit = step(&host, "b").await.unwrap();
    assert_eq!(
        (culprit.branch.as_str(), culprit.status),
        ("aura/bbad-ABC2", MergeStatus::Failed)
    );
    let fine = step(&host, "b").await.unwrap();
    assert_eq!(
        (fine.branch.as_str(), fine.status),
        ("aura/bok-ABC3", MergeStatus::Merged)
    );

    host.feed_once().await.unwrap();
    lands(&leader, "aura-lane/b", MergeStatus::Merged).await;
    assert!(on_main(&world, &fine.head));
    assert!(!on_main(&world, &culprit.head));
}
