---
name: 'Merge queue reliability: failure causes, reporting fixes, pre-ship check'
overview: Measure the queue's failure rate and causes from GitHub and main's history into docs/merge-queue-reliability.md, fix the three queue_status reporting bugs (stale live feed, landed entries twice, hub stuck at "failed" after a runner requeue), then land the highest-impact failure cuts, starting with turning on the existing pre-ship check.
created_at: 2026-12-04T19:21:17Z
author: aaa1eca82dde6b59a229dfdad0adb6b7913d28358ec5761be3d47c815216b012
model: claude/claude-opus-5-5
machine: aura-rus391-aaa1
todos:
- id: analyze
  content: Script the failure analysis from GitHub PR comments/statuses and main's history
  status: pending
- id: doc
  content: 'Write docs/merge-queue-reliability.md: rate, causes, cost, verdict, ranked fixes, decisions'
  status: pending
- id: report-verdict
  content: Message COO2 the verdict and ranked list; ask for a raw queue_status sample; ship the doc
  status: pending
- id: ask-rus388
  content: Ask RUS388 before touching factory/live.rs
  status: pending
- id: fix-stale-feed
  content: 'Fix stale live feed: started_at filter, feed_heard_at, node socket close, hub idle timeout, replay dedupe'
  status: pending
- id: fix-requeue-mirror
  content: Mirror follows a runner requeue of an entry the hub had finished
  status: pending
- id: fix-duplicates
  content: Reproduce and fix landed entries listed twice (archive re-add), with tests
  status: pending
- id: ship-reporting
  content: Test, clippy, changelog, and git_ship the reporting fixes
  status: pending
- id: preship-on
  content: Time and enable the pre-ship check; timeout does not block; ship
  status: pending
- id: blame-fix
  content: Investigate cross-entry test failures and build the matching fix or escalate
  status: pending
- id: run-record
  content: Build the run record (merge-runs.jsonl, recent_runs) or report it needs its own member
  status: pending
- id: final-report
  content: Update the doc with what landed and report to COO2
  status: pending
---

# Merge queue reliability: failure causes, reporting fixes, pre-ship check

Measure the queue's failure rate and causes from GitHub and main's history into docs/merge-queue-reliability.md, fix the three queue_status reporting bugs (stale live feed, landed entries twice, hub stuck at "failed" after a runner requeue), then land the highest-impact failure cuts, starting with turning on the existing pre-ship check.

## Todos

- [ ] Script the failure analysis from GitHub PR comments/statuses and main's history
- [ ] Write docs/merge-queue-reliability.md: rate, causes, cost, verdict, ranked fixes, decisions
- [ ] Message COO2 the verdict and ranked list; ask for a raw queue_status sample; ship the doc
- [ ] Ask RUS388 before touching factory/live.rs
- [ ] Fix stale live feed: started_at filter, feed_heard_at, node socket close, hub idle timeout, replay dedupe
- [ ] Mirror follows a runner requeue of an entry the hub had finished
- [ ] Reproduce and fix landed entries listed twice (archive re-add), with tests
- [ ] Test, clippy, changelog, and git_ship the reporting fixes
- [ ] Time and enable the pre-ship check; timeout does not block; ship
- [ ] Investigate cross-entry test failures and build the matching fix or escalate
- [ ] Build the run record (merge-runs.jsonl, recent_runs) or report it needs its own member
- [ ] Update the doc with what landed and report to COO2

<!-- end of generated header: edit below -->

## What I found while planning

**History we can reach.** The runner's `merge-history.jsonl` and the app's swarm journal are not reachable from this machine. What is: GitHub (528 PRs since 2026-11-29; the queue leaves a "The merge queue did not merge this PR" comment on every single-entry failure, with kind, reason, failing tests or conflicting files, and an output excerpt) and main's first-parent history (300 queue merges since 2026-11-29, plus 139 direct commits). From the comments: 101 failures, 51 conflicts, 49 check failures, 1 "could not land" (a fenced push, #499). No PR was ever commented as merged with flaky tests. A batch failure leaves no trace on GitHub at all: only the culprit's solo failure does. That is itself a reporting finding.

**First reading of the 49 check failures** (the doc settles each):
- Runner and infra: #164 (stale `target/b3probe` manifest), #183 (rustc 1.90 too old), #194 (gh broken pipe in a test), #216 (`Text file busy`), #326 (rust-lld undefined symbol, stale incremental), #277 (exit 127 after the repos move).
- The same test failing on several unrelated entries in a row, so not the entries' fault (target broken, a direct push, or an environment-dependent test): `router::tests::moves` on #326, #327, #328; `cli_golden` on #324 and #363, #366; `push_auth` on #438, #440, #441; `shell::pointer::tests::lists` on #333, #334; `changelog_fragments` several times.
- A check the agent could have run before queueing: build errors (#376, #381, #382, #506), q1018's `config_boundary` (#530), q1023's desktop tests (#534).
- Today's batch: q1023 (RUS376, #534) failed both `shell::pointer::tests::fold_samples::an_inbox_message_folds_and_opens_with_the_one_motion` and `shell::snapshot::graph_pinned::...` when run alone at 19:15, so it was that entry's own bug, not the combination or main (COO2 confirmed the same). `cargo test -p aura-desktop --lib` before queueing would have caught it; it cost a batch of 4 plus the split rounds.

**The pre-ship check already exists but is off.** `git_ship` runs the target's `preship` command from `.aura/merge-queue.toml` on the branch merged with the target, with `AURA_QUEUE_BASE` set, so `.aura/queue-check.sh` checks exactly the crates the queue would (`aura-exec-tools/src/git_tool/preship.rs`). This repo's config has no `preship` line, so nothing runs.

**Reporting bug 1, stale live feed.** `factory/live.rs` `this_run` takes an entry's events from its last Merge step; if the hub's feed hasn't received the new run's events, it shows the previous run's lines and `heard`. Two reasons the feed goes quiet: the node's `queue_live_handler` keeps the socket open after its pump ends (a runner restart drops the old feed, the pump returns, but the reader loop keeps waiting, and so does the hub), and the hub's `read_live` (`aura-engine-cloud` `hub/node_client/queue.rs`) has no idle timeout, although the node pings every 20 s. A reconnect also replays the runner's backlog into the hub's feed, which duplicates lines.

**Reporting bug 3, failed on the hub, merged on the runner.** The runner's requeue reuses the entry's id (`state/actions.rs` `requeue`), but the hub's mirror never follows an entry it already has as finished (`state/mirror.rs` `follow`: "a finish on the hub is never undone"). So a requeued entry that then lands stays "failed" on the hub, and a requeue from the hub is refused by the runner as merged.

**Reporting bug 2, landed entries listed twice.** Not confirmed yet. The likeliest cause: the hub keeps 100 finished entries (`Limits::keep_finished`) and polls the runner for its newest 100 (`POLL_PAGE`). Finished entries the hub has already archived can come back in the runner's page; `mirror` only matches against the queue file, so it adds them again and the page shows both the archived copy and the new one. A test will show whether this is it before I fix it. I'll also ask COO2 for one raw `queue_status` sample, to rule out that "twice" means `entries` plus `recent_landings`.

## Phase 1: the doc

Script the analysis from `gh api graphql` (PRs, comments, commit statuses on each failed head for the start time) and `git log --first-parent origin/main`, then write `repos/aura-harness/docs/merge-queue-reliability.md`:
- The failure rate: failures over entries tried (distinct branch heads that landed or failed), overall and per day, before and after batching started (q~1000).
- The breakdown by cause, using the user's categories (real bug caught, a check the agent could have run, flaky, batch interaction, stale base or conflict, runner or infra, app restart). For each I give the count, the PRs, and what it cost: queue minutes (from the pending status to the failure comment), batch entries held back, and the time from failure to the branch landing. Conflicts get their own table of the files they hit (the postgres-shadow files on 11-30, `merge-queue-roadmap.md` on 12-04: parallel work on the same files).
- A verdict for each cause on whether the logs and reports are enough to diagnose it, and what's missing: batch failures and bisection rounds leave no lasting record; app restarts and lost runs can't be seen from outside the hub; there's no queue-minutes-per-entry figure; the live feed was wrong.
- A ranked list of fixes, and a Decisions section recording the choices below.

When the doc is written, I message COO2 with the verdict and the ranked list, and ship the doc on its own branch.

## Phase 2: fix the reporting bugs (one ship)

- **Stale feed, view side.** In `factory/live.rs`, `this_run` keeps only events at or after the entry's `started_at`. A run with no events yet reads as heard at its start, so it can never show another run's lines. `coordinator_view/queue/live.rs` gains `feed_heard_at` (when the hub last heard the runner's feed at all), so a dead feed reads as a dead feed, not a stuck run. I ask RUS388 first because this file feeds their QUEUE live view. If they're mid-change there, the filter goes in `coordinator_view/queue/live.rs` only.
- **Stale feed, socket side.** `queue_live_handler` in `aura-node` ends the socket when the pump ends: a `select!` over the pump and the reader. `read_live` ends the stream after 60 s with no frame (three missed pings), so `follow_live` reconnects. `runner/link/live.rs` `follow` skips replayed events it has already put in, tracked by the newest event time per entry, kept across reconnects.
- **Requeue on the runner.** In `state/mirror.rs` `follow`, a finished hub entry that only mirrored the runner (`tested_by` set, or it never ran on the hub) follows the runner's record when the runner's `updated_at` is newer. The hub's own landings stay final.
- **Twice listed.** First a test that mirrors, archives past `keep_finished` and mirrors again. If it duplicates, `QueueState` records the newest finished time it archived, and `mirror` skips a finished runner entry at or before it, as `cleared_away` already does for a clear. `page_of` also drops an archived entry whose id and head are already in the page, as a guard.

Each fix gets a test that fails without it: `factory/live/tests.rs`, `coordinator_view/queue/live/tests.rs`, `state/mirror/tests.rs`, `processor/page` tests, the node's `tests/queue_live.rs`, and `node_client/queue.rs` tests.

## Phase 3: fixes that cut failures, highest first

Ranked from what planning showed; the doc's numbers may reorder 2 and 3. Each one goes through the queue before I start the next.

1. **Turn on the pre-ship check.** Add `preship = "bash .aura/queue-check.sh test"` to `.aura/merge-queue.toml`; the test check builds what it tests. It catches the could-have-run failures and the real bugs before they can fail a batch of 4. Before enabling it, I time it on this machine for a typical one-crate change and for a root-crate change. Decision: a pre-ship that times out (`PRESHIP_TIMEOUT`, 30 min) or can't start lets the ship go on with a warning, because the queue still gates. Only a real failure blocks. I'll check what `preship.rs` does today and change it if a timeout blocks. Docs: `software-factory.md` and the runner doc's config section.
2. **Blame only the entry for what it broke.** Diagnosis (`integrate/diagnose.rs`) already reruns failing tests on the target, but the cross-entry runs above (router moves, cli_golden, push_auth) failed several entries anyway. I check, from those excerpts and dates, whether they came before diagnosis, were build failures (which diagnosis skips), or came from direct pushes. The fix depends on that. If it's direct pushes, the fix is the ruleset decision in roadmap 3.8, which goes to COO2 and the user. If build failures on a broken target fail entries, the target is checked for build failures too.
3. **A lasting run record.** One JSON line per run (single or batch) on the runner, `merge-runs.jsonl` next to the history: the entries, the base, the outcome, failing tests, each step's duration, and whether the run was a bisection round. It's exposed as `recent_runs` in `queue_status`. This closes the "can't see batch failures" gap the doc will find. If it grows past one member's afternoon, I report it as needing its own member instead of building it.

Conflict reduction (half of all failures, but they cost the queue seconds and the agent a re-ship) goes in the doc as a coordinator-side recommendation: don't assign two members the same files at once. It's not runner code.

## Coordination and shipping

- Ask RUS388 before editing `factory/live.rs`. RUS387's list order and actions aren't touched: the duplicate and requeue fixes are in the mirror, which is the data side.
- One `git_start_task` branch per ship (doc, reporting fixes, then each fix), with a changelog fragment in `repos/aura-harness/changelog.d/` named after the branch.
- Before each ship: `cargo fmt`, `cargo clippy` for the changed crates with `-D warnings`, `cargo test -p` for each changed crate, and `bash scripts/check_file_size.sh`. Once pre-ship is on, `git_ship` runs it too.
- Report to COO2 twice: the verdict and ranked list when the doc is written, then the landed fixes.
