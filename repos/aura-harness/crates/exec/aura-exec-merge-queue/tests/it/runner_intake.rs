//! The runner taking in pushes itself: a push to an `aura/*` branch that
//! no app forwarded is found on the remote, queued once as its agent's,
//! and lands; a branch the target holds already, or one naming no agent,
//! is left alone.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::runner_link::{runner_merged, start_runner};
use crate::support;

use aura_exec_merge_queue::runner::{BranchIntake, IntakeReport, QueueRunner};
use support::*;

/// The first intake once the runner holds the landing lease (its
/// processor takes it as it starts); panics after a minute.
async fn first_intake(runner: &QueueRunner, intake: &mut BranchIntake) -> IntakeReport {
    for _ in 0..1200 {
        if let Some(report) = runner.intake_once(intake).await.unwrap() {
            return report;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the runner never held the landing lease");
}

fn queued(report: &IntakeReport) -> Vec<&str> {
    report
        .queued
        .iter()
        .map(|(branch, _)| branch.as_str())
        .collect()
}

fn why_skipped<'a>(report: &'a IntakeReport, branch: &str) -> Option<&'a str> {
    report
        .skipped
        .iter()
        .find(|(found, _)| found.branch == branch)
        .map(|(_, skip)| skip.why.as_str())
}

#[tokio::test]
async fn a_push_no_app_forwarded_is_found_on_the_remote_and_lands_once() {
    if !has_git() {
        return;
    }
    let world = world();
    let head = agent_pushes(&world, "aura/fix-rus9", "x.txt", "x\n")
        .push
        .head;
    agent_pushes(&world, "aura/no-code", "y.txt", "y\n");
    git(
        &world.agent,
        &[
            "push",
            "-q",
            "origin",
            "origin/main:refs/heads/aura/landed-rus9",
        ],
    );
    let runner = start_runner(&world).await;
    let mut intake = BranchIntake::default();

    let report = first_intake(&runner, &mut intake).await;
    assert_eq!(queued(&report), ["aura/fix-rus9"], "{:?}", report.skipped);
    assert_eq!(
        why_skipped(&report, "aura/landed-rus9"),
        Some("main holds its head")
    );
    assert_eq!(
        why_skipped(&report, "aura/no-code"),
        Some("aura/no-code names no agent code")
    );
    let entry = runner.queue().entries().await.remove(0);
    assert_eq!(
        (entry.branch.as_str(), entry.head.as_str()),
        ("aura/fix-rus9", head.as_str())
    );
    assert_eq!(entry.origin.agent_name.as_deref(), Some("RUS9"));
    assert!(entry.origin.found_on_github);

    runner_merged(&runner, "aura/fix-rus9").await;
    let again = runner.intake_once(&mut intake).await.unwrap().unwrap();
    assert!(
        again.queued.is_empty() && again.skipped.is_empty(),
        "judged once"
    );
    // A runner that forgot what it judged still queues nothing twice.
    let fresh = runner
        .intake_once(&mut BranchIntake::default())
        .await
        .unwrap()
        .unwrap();
    assert!(fresh.queued.is_empty(), "{:?}", fresh.queued);
    assert_eq!(runner.page(10).await.entries.len(), 1);
    runner.stop().await;
}
