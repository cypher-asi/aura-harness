---
name: 'Merge queue throughput: lease hand-back after hub restart, batching on'
overview: Fix the 12-minute stall when a restarted hub leaves its old landing lease for the runner to wait out, then turn on batches of 4 for this repo's queue. They ship as two merge queue entries.
created_at: 2026-12-03T21:17:27Z
author: 0cfdbf892e28ea3e767ed100776f4295d8d8652d5acd1de105516010c5a748ab
model: claude/claude-opus-5-5
machine: aura-rus299-0cfd
todos:
- id: lease-fix
  content: Release an earlier run's own live lease from a gated claim (lease.rs + lease/stale.rs)
  status: pending
- id: lease-test
  content: 'Rewrite the shut-gate lease test: runner takes the lease at once, stale holder lands nothing'
  status: pending
- id: phase1-docs
  content: Update merge-queue-runner.md §4/§5 + Decisions, add changelog entry
  status: pending
- id: phase1-ship
  content: fmt, clippy, test aura-exec-merge-queue; git_ship phase 1
  status: pending
- id: batch-branch
  content: git_start_task merge-queue-batching-on; set batch = 4 in .aura/merge-queue.toml
  status: pending
- id: batch-test
  content: Add front-culprit batch test in tests/it/batch.rs
  status: pending
- id: batch-docs
  content: Record batch size and failure handling in both docs, add changelog entry
  status: pending
- id: phase2-ship
  content: Run tests and git_ship phase 2; report to COO2
  status: pending
---

# Merge queue throughput: lease hand-back after hub restart, batching on

Fix the 12-minute stall when a restarted hub leaves its old landing lease for the runner to wait out, then turn on batches of 4 for this repo's queue. They ship as two merge queue entries.

## Todos

- [ ] Release an earlier run's own live lease from a gated claim (lease.rs + lease/stale.rs)
- [ ] Rewrite the shut-gate lease test: runner takes the lease at once, stale holder lands nothing
- [ ] Update merge-queue-runner.md §4/§5 + Decisions, add changelog entry
- [ ] fmt, clippy, test aura-exec-merge-queue; git_ship phase 1
- [ ] git_start_task merge-queue-batching-on; set batch = 4 in .aura/merge-queue.toml
- [ ] Add front-culprit batch test in tests/it/batch.rs
- [ ] Record batch size and failure handling in both docs, add changelog entry
- [ ] Run tests and git_ship phase 2; report to COO2

<!-- end of generated header: edit below -->

## What caused the idle gap

Git history for 2026-12-03 shows two different landers. The runner lands under its own ids with no agent credit: q30 at 20:22 and q32 at 20:27, both authored by "aura merge queue". The **hub** lands under its ids with agent credit, because only the hub's integrator has `with_credit`: q846 at 20:48 and q819 at 20:52 (commit time; it landed at 20:55:30 after its checks). After that, n3o pushed straight to main at 20:58:52. So the runner had been stopped, the hub was landing, and the app was restarted around 20:58 to 20:59.

The restart is what stalled the queue:

- The hub's lease owner is stable across restarts (`hub_owner` in `aura-app/src/event_loop/factory/runner.rs`, a hash of the repo's common dir).
- A restarted app turns the runner on again with its takeover gate shut. In `RemoteLease::next_epoch` (`aura-exec-merge-queue/src/lease.rs`), a gated lease that finds its own owner's live lease, which it doesn't hold in this process, returns `Standby`. It neither renews that lease nor releases it.
- The runner then sees a live lease held by `hub:…` (`Ownership::HeldBy`) and waits for it to expire plus the skew: ttl 10 min + skew 2 min after the old process's last renewal.
- The hub renews every 60 s while a run is going (`step_renewing`). If the last renewal was around 20:58:31, the lease became takeable at about 21:10:31. The runner polls every 15 s, so it would claim at about 21:10:44, which is when q827 started.

Nothing was held or paused, and main was fine. The lease was simply orphaned. The test `a_hub_whose_gate_is_shut_leaves_an_earlier_runs_lease_to_its_runner` asserts exactly this behaviour today, since the runner only takes the lease after the clock moves 13 minutes. This is inferred from git: the hub's logs and `merge-history.jsonl` live on the user's machine, which I can't read from here. Every number lines up, though.

## Phase 1: the restarted hub lets go of its old lease

When a gated lease finds a live lease under its own owner that it doesn't hold in this process, it releases it with the existing compare-and-swap, dated expired (the same record `release` writes). It then returns `Standby`, and the runner takes the lease on its next poll, within about 15 s instead of 12 minutes.

Why this is safe:

- Only a processor calls `claim`, and a processor holds the repo's OS-level `ProcessorLock`. The owner name comes from the repo's common dir, so the same owner means the same queue dir and lock. A claimer that doesn't hold its own owner's lease is therefore looking at one left by a dead process.
- Even if an older process were somehow still alive, landing is fenced on the lease sha (`push_fenced`). Its push comes back `NotOwner` and moves nothing.
- A lease already released (expires 1970) or expired past the skew is left alone, so polls don't push again and again.

Changes:

- `src/lease.rs`: in `try_claim`, on `Err(Ownership::Standby)` call a new helper, and add a line to the module's invariants. To keep `lease.rs` under 500 lines, the helper goes in a new child module `src/lease/stale.rs`, as `impl RemoteLease { async fn let_go_of_earlier_run(&self, current: Option<&Held>, now) }`. It commits an expired record at the same epoch and calls `swap(found.sha, new)`. It logs `info` on a release and `warn` on a git error, and in both cases still returns `Standby`.
- `tests/it/lease.rs`: rewrite the shut-gate test as `a_restarted_hub_lets_its_earlier_runs_lease_go_to_the_runner_at_once`. The restarted hub's claim is `Standby`. The lease on origin reads owner `hub:h1` with expired `expires_at`. The runner's claim is `Owned` with the clock unmoved, which fails without the fix. The old process's `push_fenced` returns `NotOwner` and main doesn't move. A second claim by the restarted hub leaves the lease ref unchanged.
- `docs/merge-queue-runner.md`: update §4 item 4 and §5 ("Never held for good") to say what happens now, and add a short **Decisions** note: a restarted hub releases its earlier run's lease instead of waiting out ttl + skew.
- `repos/aura-harness/changelog.d/merge-queue-throughput-rus299.md`.
- Run `cargo fmt`, `cargo clippy -p aura-exec-merge-queue --all-targets -- -D warnings` and `cargo test -p aura-exec-merge-queue` from `repos/aura-harness`, then `git_ship` from the current branch `aura/merge-queue-throughput-rus299`.

This takes effect once the user's app runs a build that includes it. The fix is in the hub's gated lease, so it needs an app rebuild and restart.

## Phase 2: batching on, batch size 4

Batching is fully built: `QueueState::claim_batch`, `GitIntegrator::land_batch` (chain of merges, one test run on the tip, one fenced push of the tested tip), `Planner` bisection, and `AURA_QUEUE_BASE` / `AURA_QUEUE_BATCH` support in `.aura/queue-check.sh`. Integration tests in `tests/it/batch.rs` already cover it. It is off only because commit 14109230f (2026-12-02) set `DEFAULT_BATCH = 1`, and `.aura/merge-queue.toml` sets no `batch`. `queue_status`'s `"batch": false` just means fewer than two entries are under test (`coordinator_view/queue.rs`).

It is switched on per repo by `batch = N` in the target's `.aura/merge-queue.toml`. `configured_batch` reads that file at each step from the target as last fetched, so it takes effect on its own once the commit lands on main, with no restart or setting.

Changes, on a fresh branch from `git_start_task("merge-queue-batching-on")`:

- `.aura/merge-queue.toml`: add `batch = 4` with a comment. Size 4 is the doc's §7 pick: at a 5 to 10% failure rate it cuts test runs per entry to 0.44 to 0.60, close to 8's gain, while keeping bisection short and the worst case within 15% of one at a time.
- `tests/it/batch.rs`: add `a_bad_entry_at_the_front_of_a_batch_fails_alone_and_the_entries_behind_it_land`, with the queue `[bad, a, c]` at batch 4. a and c merge, bad fails as a `Check` failure with one attempt, and main moves only to tested commits that never contain bad's head. With the existing middle-culprit test, this covers both requirements: a failing batch never lands a broken entry, and a passing entry isn't stuck behind a failing one.
- `docs/merge-queue-runner.md` Status, §7 and §9, plus `docs/software-factory.md` (the config block, the paragraph under it and the FAQ row "Tested together or one at a time?"): record that this repo runs batches of 4, why, and the failure handling. A failed batch fails no entry and is halved until the culprit runs alone; only that entry is failed and reported. Conflicts, a moved branch or a closed PR cut the chain before testing. A broken target or a flaky test is diagnosed before bisection.
- `repos/aura-harness/changelog.d/merge-queue-batching-on-rus299.md`.
- Run the tests, then `git_ship`.

## Risks to report

- A failing batch costs extra runs while it is narrowed down. Above roughly 25% failing entries, batching costs up to about 15% more than one at a time.
- A flaky test can fail a batch. The flake rerun usually catches it.
- Entries in a batch land together, after the whole batch's checks pass, which run with `--no-fail-fast`.
- PRs show a "pending, in a batch" status while they are tested.
- A hub older than batching rejects the `batch` key. Every current hub and runner build has it.
