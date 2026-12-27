//! aura-exec-merge-queue's integration tests. They share one binary, since each
//! test binary links the crate and all of its dependencies again; add a test
//! file here as a module, not as a file of its own in `tests/`.

mod batch;
mod broken_target;
mod check_timeout;
mod conflict_probe;
mod conflicts;
mod credit;
mod diagnose_rounds;
mod drain;
mod empty_remote;
mod fetch_refs;
mod git_integration;
mod github_checks;
mod github_lag;
mod landed_entries;
mod lease;
#[cfg(unix)]
mod lease_push;
mod lease_recovery;
mod lease_release;
mod live_feed;
mod outside_moves;
mod outside_pushes;
mod overlap;
mod pipeline;
mod pull_requests;
mod push_auth;
mod reproducible_landing;
mod required_checks;
mod retarget;
mod run_record;
mod runner;
mod runner_claims;
#[cfg(target_os = "linux")]
mod runner_crash;
mod runner_handback;
mod runner_hold;
mod runner_hub;
mod runner_ids;
mod runner_intake;
mod runner_landed;
mod runner_link;
mod runner_mirror;
mod runner_preship;
mod runner_runs;
mod runner_standby;
mod runner_start;
mod runner_switch;
mod runner_trouble;
mod runner_unsent;
mod runner_view;
mod scan;
mod staged_status;
mod support;
mod target_and_worktree;
mod tree;
mod union_conflicts;
mod unproven_target;
mod watchdog;
