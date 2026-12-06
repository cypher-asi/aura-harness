---
name: Runner lease log, git_ship budget, runner build re-check
overview: The lease is not actually changing hands. The real faults are a log line that names no repo and repeats on every renewal, a pre-ship check allowed more time than the tool call has, and a hub that checks a runner's build only when it links to it. This plan fixes all three with tests, lands them, then moves the runners onto the hub's build while they are idle.
created_at: 2026-12-05T01:15:03Z
author: 53e61b9df2950164c96b99a3953fa49081b18d90ed0f30b47358bbe4328d5f16
model: claude/claude-opus-5-5
machine: aura-rus420-53e6
todos:
- id: start
  content: git_start_task for the runner lease / git_ship fixes
  status: pending
- id: lease-log
  content: Log the lease holder only on owner change, with the repo; tests
  status: pending
- id: ship-budget
  content: SHIP_BUDGET caps the pre-ship check inside the tool call; tests incl. MAX_TOOL_RUN guard
  status: pending
- id: build-recheck
  content: Carry node build on StartedRunner, recompute outdated each poll; tests
  status: pending
- id: changelog
  content: Add changelog fragment in repos/aura-harness/changelog.d
  status: pending
- id: checks
  content: fmt, clippy -D warnings, crate tests, file size check
  status: pending
- id: ship
  content: git_ship and confirm it lands through the queue
  status: pending
- id: runners
  content: Get runners onto main's build while idle (needs hub restart or HOST Stop/Start); report
  status: pending
---

# Runner lease log, git_ship budget, runner build re-check

The lease is not actually changing hands. The real faults are a log line that names no repo and repeats on every renewal, a pre-ship check allowed more time than the tool call has, and a hub that checks a runner's build only when it links to it. This plan fixes all three with tests, lands them, then moves the runners onto the hub's build while they are idle.

## Todos

- [ ] git_start_task for the runner lease / git_ship fixes
- [ ] Log the lease holder only on owner change, with the repo; tests
- [ ] SHIP_BUDGET caps the pre-ship check inside the tool call; tests incl. MAX_TOOL_RUN guard
- [ ] Carry node build on StartedRunner, recompute outdated each poll; tests
- [ ] Add changelog fragment in repos/aura-harness/changelog.d
- [ ] fmt, clippy -D warnings, crate tests, file size check
- [ ] git_ship and confirm it lands through the queue
- [ ] Get runners onto main's build while idle (needs hub restart or HOST Stop/Start); report

<!-- end of generated header: edit below -->

## What the evidence says

**Lease "flapping" is a logging artefact, not a fight.** On GitHub I read the lease on cypher-asi/aura-harness (`refs/aura-queue/lease`) every 4 seconds. It stayed `runner:aura-queue-8ca31cee`, epoch 11, and the expiry moved forward once a minute. Each change of holder adds one to the epoch, so two runners fighting would push it up all the time. Runner names are `aura-queue-<repo tag>` (`runner_spec`, `repo_tag` = blake3 of the repo name). By working out the tags I found that `32baa0e9` is **cypher-asi/cypher**'s runner: its lease is on that repo, epoch 5. `8ca31cee` is aura-harness's runner. `8ecc1b6e` matches no repo this token can list, so it is a third repo. The hub runs one queue per repo. Each queue that is waiting logs "Another merge queue lands for this repo; waiting" from `Processor::wait_for_landing` (`processor/lease.rs`), and there are two problems with that line:

- It doesn't name the repo, so lines from different repos look like one repo changing hands.
- It logs again whenever `Ownership` changes. `Ownership::HeldBy` includes `until`, which moves at every renewal, so the line repeats about once a minute per repo. Two repos interleaved give the 8–9 second "alternation" ENG25 saw.

The compare-and-swap on the lease already lets only one runner hold a repo's lease (`tests/it/lease.rs`). I will cover the backing-off case with a new test, not new locking.

**git_ship hangs because its pre-ship check is allowed 30 minutes inside a 10-minute tool call.** `git_tool/preship.rs` runs `.aura/queue-check.sh test` with `PRESHIP_TIMEOUT` = 30 min. Its documented design is that a check that doesn't finish lets the ship go on with a warning. But the hub's agent loop caps every tool at `MAX_TOOL_RUN` = 10 min (`aura-app/src/long_run.rs`). On a 4-core agent machine, testing a widely used crate takes longer than that. The outer timeout drops the future (killing the check), so the fetch-and-push step never runs and nothing is pushed. git_ship never talks to the lease or the runner, so the lease is not the cause.

**The runners stayed on 37271e947176 because the hub checks the build only when it links to a runner.** `CloudHub::runs_other_build` is computed once, at claim (`hub/queue_runner.rs`). `link_to` (`factory/runner/start.rs`) stores the result in `RunnerHook::outdated`, and nothing computes it again. At 00:29:20 the cloud binary was still the old one. The rebuild finished at 00:35, and the supervisor's `Action::Upgrade`/`Drain` never fired.

## Fix 1: say which repo, and only when the holder changes

- In `processor/lease.rs`, compare the last reported ownership by kind and owner, ignoring `until`, through a small pure function such as `fn same_holder(a: &Ownership, b: &Ownership) -> bool`.
- Add the repo to the two log lines ("Another merge queue lands…" and "holds the landing lease now"): `repo = %self.queue.inner.repo.top.display()`, plus `owner` as a field. Add it to the renewal warning in `keep_renewing` as well.
- Tests: a unit test that a renewal (same owner, later `until`) is not a new holder, but a different owner, `Standby` or `Unknown` is. A processor test in `processor/lease/tests.rs` uses a fake integrator whose `own_landing` returns `HeldBy` with a moving `until`. It checks that the processor keeps waiting, lands nothing and never claims. That covers "others back off cleanly".

## Fix 2: git_ship finishes within its tool call

- In `git_tool/ship.rs`, add `pub const SHIP_BUDGET: Duration` = 9 min, the whole budget for one ship, and start an `Instant` when `git_ship_impl` begins.
- In `preship.rs`, the check's limit becomes the smaller of `PRESHIP_TIMEOUT` and what is left of the budget after keeping enough back for the push (the push policy's attempts × per-attempt timeout, at most 2 min). A check cut short this way takes the existing "did not finish; shipped anyway, the merge queue checks it" path. The answer says how long the check was given. If nothing is left (the fetch or merge used up the budget), the check is skipped with that reason rather than started.
- Export `SHIP_BUDGET` from `aura_exec_tools::git_tool`. Add a test in `aura-app/src/long_run.rs` asserting `MAX_TOOL_RUN > SHIP_BUDGET`, so the two can't drift apart again.
- Tests in `git_tool/tests/preship.rs`: with a small budget, a `sleep` pre-ship command is cut at the budget and the ship still pushes and queues. A budget already used up skips the check and still ships.

## Fix 3: re-check the runner's build every poll

- Add `build: Option<String>` to `StartedRunner`: the node's build digest from the claim (`claimed.build`), which the claim already reads.
- Keep it on `RunnerHook` (`node_build: Mutex<Option<String>>`), set in `link_to`.
- In `facts.rs`, before reading `outdated`, recompute it on each poll as `outdated_against(node_build, cloud.hub_build().await)`. `hub_build()` only stats the file unless it changed, so this is cheap. When the result flips to Some, log once, "The hub's cloud build changed; the runner is now outdated", and mark the HOST row's build as outdated.
- The supervisor already upgrades an idle runner at once and drains a busy one first (`supervisor.rs`, `update.rs`), so no new action is needed.
- Tests: unit tests of `outdated_against` (same build, other build, unknown node build, no hub build). A supervisor test shows that a hub build changing after the link leads to `Action::Upgrade` when idle and `Action::Drain` when busy.

## Shipping and the runners

- Branch via `git_start_task`. Add the changelog fragment `repos/aura-harness/changelog.d/<branch>.md` under one `###` title covering all three fixes. Run `cargo fmt`, `cargo clippy -p aura-exec-merge-queue -p aura-exec-tools -p aura-engine-cloud -p aura-app --all-targets -- -D warnings` and the affected crates' tests, check file sizes (`scripts/check_file_size.sh`), then `git_ship`. That ship is the "git_ship completes normally" check.
- Runners: this machine has no boxd CLI or runner tokens, and the hub's re-check (fix 3) only works once the hub runs the new build. So after landing I will check the runners' `/health` builds if they can be reached. Then I will ask COO2 (needs_user) to restart the hub app on main, or use HOST → Stop/Start on each runner. Each restart happens only while that repo's queue has nothing Running (checked on the QUEUE tab or the `refs/aura-queue/lease` + queue state). A runner woken by the hub gets the hub's build on wake (`start_queue_runner`). Only `8ca31cee` belongs to aura-harness. The other two runners serve cypher-asi/cypher and a third repo.

## Decisions

- No change to lease ownership logic. The remote compare-and-swap already gives one holder per repo, and the epoch on GitHub shows no handovers.
- `SHIP_BUDGET` = 9 min, a constant in git_tool tied by a test to `MAX_TOOL_RUN`, rather than a new `ToolConfig` field threaded through every caller.
- A pre-ship check cut short by the budget ships with a warning, as the existing design for timeouts says, rather than failing the ship.
- Build re-check is per poll (15 s while busy), relying on `hub_build()`'s cached stat, rather than a separate timer or a hook into the rebuild.
