---
name: 'Merge queue: runner failures as holds (fix 8)'
overview: 'Make the merge queue tell runner and infrastructure trouble apart from an entry''s own fault: trouble holds the queue with a clear reason (shown in queue_status and recorded as a held run with cause runner or forge), the entry keeps its place, and real entry faults still fail it.'
created_at: 2026-12-04T21:10:34Z
author: 082fd32e79cb5f560841b47c562b30c3e5b8ccb172f8f78da7489ac777793203
model: claude/claude-opus-5-5
machine: aura-rus402-082f
todos:
- id: hold-kind
  content: Add HoldKind::Runner and Unknown; map them in runs/attribute.rs hold_cause
  status: pending
- id: classifier
  content: 'Write integrate/trouble.rs: git_trouble, check_symptom, hold builders, with unit tests'
  status: pending
- id: stop-from
  content: Route QueueError, push_failed, worktree and checks_at errors through the classifier
  status: pending
- id: fetch
  content: 'Classify fetch failures: missing entry branch via ls-remote, missing target holds'
  status: pending
- id: checks
  content: 'settle_trouble in check(): clean-cache retry, then compare against the plain target'
  status: pending
- id: status
  content: Add queue_status hold object and the Runner wording in notes.rs held_line, with tests
  status: pending
- id: it-tests
  content: Add tests/it/runner_trouble.rs covering hold, entry fault, retry pass, missing target, gone branch
  status: pending
- id: doc
  content: Update the reliability doc (fix 8 done, how it works, decisions) and add a changelog fragment
  status: pending
- id: verify-ship
  content: Run fmt, clippy -D warnings, tests and the file-size check; then git_ship
  status: pending
---

# Merge queue: runner failures as holds (fix 8)

Make the merge queue tell runner and infrastructure trouble apart from an entry's own fault: trouble holds the queue with a clear reason (shown in queue_status and recorded as a held run with cause runner or forge), the entry keeps its place, and real entry faults still fail it.

## Todos

- [ ] Add HoldKind::Runner and Unknown; map them in runs/attribute.rs hold_cause
- [ ] Write integrate/trouble.rs: git_trouble, check_symptom, hold builders, with unit tests
- [ ] Route QueueError, push_failed, worktree and checks_at errors through the classifier
- [ ] Classify fetch failures: missing entry branch via ls-remote, missing target holds
- [ ] settle_trouble in check(): clean-cache retry, then compare against the plain target
- [ ] Add queue_status hold object and the Runner wording in notes.rs held_line, with tests
- [ ] Add tests/it/runner_trouble.rs covering hold, entry fault, retry pass, missing target, gone branch
- [ ] Update the reliability doc (fix 8 done, how it works, decisions) and add a changelog fragment
- [ ] Run fmt, clippy -D warnings, tests and the file-size check; then git_ship

<!-- end of generated header: edit below -->

## How it works today

Fix 4 landed on main as q1067, so this branch starts from main at `188a5c4350` and builds on the run record. Every way an entry run can stop goes through `Stop` in `crates/exec/aura-exec-merge-queue/src/integrate.rs`. Only three cases hold the queue today: a refused GitHub login (`access::login_hold`), a forge that `gh` can't reach (`pull_request::forge_stop`) and a lost lease (`land.rs`). Everything else ends as `Stop::Fail`, mostly `FailureKind::Other`. That includes git network errors on fetch or push, a local git timeout, disk and file errors in the worktree, a target branch the remote lacks, and checks that couldn't start, exited 127 or hit a stale linker cache. The run record then shows these as `failed`/`other`, the agent is told to fix its branch, and it ships the same branch again (§4.5 of `docs/merge-queue-reliability.md`).

Crashes and stalls already put entries back (recorded as `interrupted` with cause `restart` or `stall`). A lost lease and an unreachable `gh` already hold. So the gap is in how git, the file system and checks report their failures.

## A new hold kind and one classifier

- Add `HoldKind::Runner` to `report.rs`: the runner's machine or tools can't do the work, and nothing is wrong with the entry. Also add a `#[serde(other)] Unknown` variant so that a later kind can't break an older hub's page. Map `Runner` to `RunCause::Runner` and `Unknown` to `RunCause::Unknown` in `runs/attribute.rs` `hold_cause`, and update the module doc that says `other` waits for fix 8.
- Add `integrate/trouble.rs` with pure functions plus the hold builders:
  - `git_trouble(command, said)` reads a git error and returns `Forge` or `Runner`. It returns `Forge` for network or GitHub markers (could not resolve host, connection refused/reset/timed out, failed to connect, early EOF, RPC failed, remote end hung up, HTTP 5xx, internal server error, service unavailable, SSL or TLS errors) and for a timeout of a remote command (`fetch`, `push`, `ls-remote`). It returns `Runner` for could not start git, a timeout of a local command, no space left on device, disk quota, read-only file system, out of memory, too many open files, a leftover `.lock` file and `is corrupt`. Anything else returns `None` and keeps failing the entry.
  - `check_symptom(&CheckFailure)` names runner trouble in a check: it couldn't start (`!exited && !timed_out`), exit 127, `undefined hidden symbol`, linker not found or killed, `requires rustc`, no space left on device, or a missing manifest (could not find `Cargo.toml` or failed to load manifest). A timed-out check is not a symptom (decision below).
  - `runner_hold(reason, target_tip, excerpt)` uses `RUNNER_RETRY` (10 minutes); `forge_hold(reason)` reuses the 5-minute forge retry. Both set `target_tip` where known, so the hold ends early when main moves.
- In `impl From<QueueError> for Stop`: after the login check, a `Git` error that `git_trouble` classifies becomes the matching hold. `Io` and `TimedOut` errors become runner holds. Other errors still fail the entry.
- In `access::push_failed`, network markers in a failed push's stderr hold as `Forge`.
- In `integrate/worktree.rs` `blocking` and in `checking.rs` `checks_at`, a failed join or a file-system error in the queue's own folders becomes a runner hold, not an entry failure.

## Missing branches: whose fault?

`fetch` in `integrate.rs` now sends a fetch error through `fetch_failed`:

- An error that says `couldn't find remote ref refs/heads/<entry branch>` triggers an `ls-remote` of that branch. If the branch is listed, the runner's fetch is at fault and the queue holds as `Runner`. If it is not listed, the branch is gone and the entry fails with "branch X is gone from <remote>", as before. If `ls-remote` errors, its own error is classified (a network error holds as `Forge`).
- A missing target ref on the remote, or a local target branch that doesn't exist, holds as `Runner`: the reason names the target, and every entry would fail the same way.
- A head commit missing after a successful fetch still fails the entry. It means the branch was force-pushed.

The verdict for the `ls-remote` answer goes in a pure function, so each answer can be unit-tested without a network.

## Check failures that look like the runner's

`checking.rs` `check()` hands a failed check with a symptom to `GitIntegrator::settle_trouble`, a new function in `integrate/trouble.rs`:

1. It clears the incremental build state in the check's cache (each `incremental` folder one or two levels under the `CARGO_TARGET_DIR` from `check_env`, removed in `spawn_blocking`, errors logged). Then it runs the same check once more on the merge. If it passes, the check counts as passed with a note: "build passed when run again on a clean build cache (exit 127)".
2. If it fails again with no symptom, it is an ordinary failure and takes the usual path (`check_failed`, then `diagnose` for tests).
3. If it fails again with a symptom, the check runs on the plain target in the worktree, logging to `check.target.log`. If the target fails too, the queue holds as `Runner` with the symptom, the target's tip and the log's tail as the excerpt. If the target passes, the entry caused it, and it fails as a `Check` failure whose reason says it fails on the merge and passes on the target.

Step 3 keeps an entry that really breaks the build (deletes a manifest, calls a missing script) from holding the queue forever. It costs one run on the target, and only after the retry also showed a symptom. Pipeline workers need no change: their failures only narrow a batch, and an entry is only failed when it runs on its own, which goes through `check()`.

## What queue_status and agents see

- `coordinator_view/queue/mod.rs` `queue_status` keeps `held` (the reason) and adds a `hold` object for the queue's own hold (not a broken target): `kind`, `reason`, `since`, `retry_at`, and `excerpt` cut to 300 characters. It is null without a hold.
- `factory/notes.rs` `held_line` adds the `Runner` wording ("the queue's runner can't run the checks: its machine or tools"), and `Unknown` gets a generic line.
- A held run is already recorded with outcome `held` and the cause from `hold_cause`, so held runs show `runner` or `forge` in `recent_runs` and `run_stats` with no further change.

## Tests (each fails without the change)

Unit tests:
- `trouble.rs`: a table for `git_trouble` (forge markers, runner markers, a remote versus a local timeout, a plain merge error is `None`), for `check_symptom` (exit 127, could not start, linker, disk, manifest, an ordinary `exit 101` is `None`, a timeout is `None`), and for the missing-branch verdict.
- `From<QueueError>`: a network error holds as `Forge`, a disk error holds as `Runner`, an unknown git error fails the entry.
- `attribute`: a single run held as `Runner` is recorded `held`/`runner`.

Integration tests go in a new `tests/it/runner_trouble.rs` with `mod runner_trouble;` in `tests/it/main.rs`, using the support world and a fake check script on main:
- A check that always exits 127: the entry stays queued and uncharged with no failure, a `Held` event with `HoldKind::Runner` is announced, and `recent_runs` has `held`/`runner`.
- A check that exits 127 only while the entry's file exists: the entry fails as a `Check` failure that says it passes on main.
- A check that exits 127 the first time only (a mark file outside the tree): the entry merges, and its detail notes the clean-cache retry.
- A remote with no `main` branch: the entry holds as `Runner`, not failed.
- An entry branch deleted from the remote before it runs (not landed): the entry still fails, saying the branch is gone.
- An ordinary failing check (`exit 1`) still fails the entry. Existing tests cover this; it is checked in the run.

`aura-app`: extend the queue_status test so that a page holding a runner hold shows `hold.kind == "runner"` and the reason. Also check that the `held_line` wording covers `Runner`.

## Doc, changelog, checks

- `docs/merge-queue-reliability.md`: mark fix 8 done in the §7 table and the §8 status table, and describe how it works. In §9 Reading the run record, update the cause table so `runner` and `forge` also mean held runs and `other` is what's left. Add the decisions below to §9 Decisions, and replace the "stays `other` until fix 8" decision.
- Add `repos/aura-harness/changelog.d/merge-queue-runner-failures-as-holds-rus402.md`.
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-exec-merge-queue -p aura-app --all-targets -- -D warnings`, `cargo test -p aura-exec-merge-queue` and the `aura-app` coordinator_view tests, plus `bash scripts/check_file_size.sh`. Then call `git_ship`.

## Decisions

- **Clean cache means the incremental build state, not the whole build cache.** Fix 8 asks to retry once on a clean cache. Stale incremental state is the known linker cause (#326), and wiping the whole cache would turn each retry into a cold build of the workspace.
- **The target decides after a second symptom.** A failure that still looks like the runner's after the clean retry is compared against the plain target: failing there holds, passing there fails the entry. There is no per-entry cap, which would end up failing entries for a long runner outage, the very thing this fix removes.
- **Hold retry is 10 minutes for runner trouble**, and the hold ends early when the target moves. Forge holds keep their 5 minutes.
- **Timeouts stay entry failures.** A check or run that passes its time limit may be the entry's own hung test, and a hung check is not run again today either.
- **Crash and stall recovery is unchanged.** Those runs already go back to wait and are recorded as `interrupted`/`restart` or `stall`. The failure after `max_attempts` interruptions stays as the guard against an entry that crashes the runner.
- **Unknown git errors still fail the entry**, recorded as `other`. Only listed markers hold, so a new kind of entry fault can't block the queue.
- **New hold kinds are tolerated** through `HoldKind::Unknown`. A hub older than this change can't read a `runner` hold, but the runner always runs the hub's own build, so the hub is never the older one.
