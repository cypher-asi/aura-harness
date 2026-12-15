# Merge queue reliability: why entries fail, and whether we can tell

A review of every merge queue failure we can reach, written on 2026-12-04
(main at `d3e3d7f`, after q1022). It asks two questions: why entries
fail, and whether the queue's logs and failure reports are good enough
to tell us what to fix. It builds on
[merge-queue-runner.md](merge-queue-runner.md) and
[merge-queue-roadmap.md](merge-queue-roadmap.md).

Where this doc says *likely*, the cause comes from the failure's output
and the order of main's commits, not from a rerun. Section 6 lists what
would confirm it.

## 1. The short version

- **About 1 in 5 queue runs fails** (101 failures, 363 landings, since
  2026-11-29). Half of the failures are merge conflicts. Conflicts cost
  the queue seconds; they cost the agent a pull and a re-ship.
- **Of the 50 failed checks, at most 13 were the entry's fault in a way
  the queue had to catch.** 21 (42%) were a main that was **already
  broken**, almost always by a direct push. The queue blamed them on
  whoever came next. 5 were flaky or environment-bound tests and 5 were
  the runner or its machine. 6 were stale bases: the branch built alone
  but not merged with a newer main.
- **The queue's diagnosis never runs on this repo.** It is meant to rerun
  failing tests, call them flaky when they pass, and hold the queue when
  main fails them too. It gives up when the check is a script
  (`failure::rerun_command` only knows `cargo test`), and this repo's
  check is `.aura/queue-check.sh`. So no failure has ever been called
  flaky or a broken main. Every one was charged to the entry.
- **The pre-ship check already exists but is turned off.** `git_ship` can
  run the queue's own check on the branch merged with main before it
  pushes (`aura-exec-tools` `git_tool/preship.rs`). This repo's
  `.aura/merge-queue.toml` has no `preship` line, so nothing runs. 19
  failures (13 the agent could have run, 6 stale bases) would have failed
  on the agent's machine instead. Today's batch (q1023) is one of them.
  *Now on* (section 8).
- **Verdict on reporting:** each *single* failure is reported well
  (reason, failing tests, output excerpt, conflicting files). But the
  report says *what* failed, not *why*: it can't tell the entry's bug
  from a broken main, a flake or the runner. Batch failures, bisection
  rounds and app restarts leave no lasting record we can read (fix 4
  now records them, section 9). The
  queue's status on PRs has been missing since the runner took over.

## 2. Where the numbers come from

- **GitHub**: all 528 PRs, with their comments and commit statuses. The
  queue comments "The merge queue did not merge this PR" on every entry
  that fails on its own, with the kind, reason, tests or files, and
  output. There are 101 such comments, 2026-11-29 01:41 to 2026-12-04
  19:15 UTC, on 61 PRs.
- **main's first-parent history**: 257 `(qN) through the merge queue`
  merges since 2026-11-29, plus 139 direct commits.
- **Not reachable from here**: the runner's `merge-history.jsonl`, its
  run logs and tracing log, and the app's swarm journal. A batch failure
  and its bisection rounds are recorded only there (section 5).

Each failure was classified by hand from its reason and output, checked
against which commits reached main just before it. The scripts were
one-off (`gh api graphql` over PRs, comments and statuses; `git log
--first-parent`); the classification is in the appendix.

## 3. Failure rate

| Day (UTC) | PRs landed | Failures | Rate | Of which conflicts |
|---|---|---|---|---|
| 11-29 | 115 | 16 | 12% | 6 |
| 11-30 | 39 | 32 | 45% | 16 |
| 12-01 | 10 | 9 | 47% | 2 |
| 12-02 | 69 | 16 | 19% | 9 |
| 12-03 | 36 | 6 | 14% | 2 |
| 12-04 | 94 | 22 | 19% | 16 |
| **All** | **363** | **101** | **22%** | **51** |

Rate is failures over failures plus landings: each failed run counts,
including a PR failing again. 61 distinct PRs failed at least once; 2
never landed (#330 closed, #469 open after 4 conflicts), and #534
(q1023, today) is waiting on its fix.

Without conflicts, the **check failure rate is about 12%** (50 of 413).
That number matters for batching: the runner doc's table puts `batch = 4`
at 0.60 test runs per entry when 10% fail, and 0.44 when 5% fail. Halving
the check failure rate cuts the queue's machine time per entry by about a
quarter.

## 4. Failures by cause

| Cause | Failures | PRs | Share | Queue time each | Failure to landing, median / p90 |
|---|---|---|---|---|---|
| Stale base or conflict: textual conflict | 51 | 31 | 50% | seconds (merge step) | 29 min / 15 h |
| Broken main blamed on the entry (*target broken*) | 21 | 17 | 21% | a full check, about 5 to 10 min | 23 min / 54 min |
| A check the agent could have run (its own bug) | 13 | 10 | 13% | a full check | 35 min / 8.4 h |
| Stale base: builds alone, not merged with main | 6 | 5 | 6% | a build, about 3 to 5 min | 23 min / 42 min |
| Flaky or environment-bound test | 5 | 5 | 5% | a full check | 20 min / 87 min |
| Runner or infra | 5 | 5 | 5% | a build or less | 38 min / 63 min |
| Batch interaction | 1 known (q964) | 1 | | a batch plus bisection | not on GitHub |
| App restart | 0 seen | | | stalls, not failures | not on GitHub |
| Real bug only the queue could catch | 0 | | | | |

"Failure to landing" is from the failure comment to the PR's merge: the
agent's time to notice, fix and re-ship, plus the queue's wait. Queue time
is estimated from landing intervals (median 3 min, p75 6 min between
landings on 12-04) because the start of each failed run isn't recorded
anywhere we can read (section 5).

**Since `batch = 4` (12-03 21:24 UTC), a check failure costs more.** A
failing entry fails the whole batch first. The batch is then halved until
the culprit fails alone: with 4 entries, a batch run plus 2 or 3
narrowing runs, each holding the other 3 entries back. Today's q1023 cost
4 entries a batch run plus the split, about 15 to 25 minutes of queue
time for a failure `cargo test -p aura-desktop --lib` would have shown
in a minute.

### 4.1 Conflicts (51)

Conflicts cluster where several members edit the same files at once:

| Files | Conflicts | When |
|---|---|---|
| `docs/postgres-migration.md`, `aura-store-shadow/src/lib.rs`, `aura-db/src/rows.rs`, `db_shadow/mod.rs`, `domains/mod.rs` | 15 entries, up to 4 times each (#297, #300, #301, #304 to #312) | 11-30 03:45 to 04:21: the Postgres phase, 8 branches on the same files |
| `docs/merge-queue-roadmap.md`, `aura-exec-merge-queue/src/runner.rs` | 11 (#465, #469, #472, #473) | 12-04 04:49 to 05:48: four queue branches each adding to the roadmap |
| `aura-ui-terminal/src/app/*`, `aura-ui/src/icon/*` | 9 (#365, #368, #376) | 12-02 20:40 to 22:00 |

The repeats are the cost: #300, #301 and #469 conflicted 4 times each. A
member re-ships, and by the time its entry runs another landing has
touched the same file again. The report itself is good: it names the
files and main's commit.

### 4.2 Broken main blamed on the entry (21)

The same tests failed on unrelated entries back to back, each right
after commits pushed straight to main:

| Tests | Entries | Direct commits just before |
|---|---|---|
| `router::tests::moves::*` | #326, #327 (twice), #328, 12-01 23:12 to 23:38 | n3o, 12-01 22:34 to 23:02 |
| `cli_golden::cli_golden_login_help`, `logout_help` | #322, #324, 12-01 18:44, 18:52 | n3o, 12-01 18:41 (MEMBERS sections) |
| `cli_golden::cli_golden_desktop_help`, `run_help` | #363, #366, 12-02 20:36, 20:45 | n3o, 12-02 20:30 to 20:35 |
| `shell::pointer::tests::lists::*` | #333, #334, 12-02 05:35, 05:40 | n3o, 12-02 04:00 to 05:47 |
| `push_auth::without_a_token_git_cant_sign_in_*` | #438, #440, #441, 12-03 23:48 to 23:57 | n3o, 12-03 23:20 (merge into main) |
| `changelog_fragments::*`: "fragment coordinator-token-burn.md must start with a `### ` title" | #313 (twice), #314 (twice), #315, #316, 11-30 | a fragment already on main |
| same, `finish-runner-boot-proof-2-rus362.md` | #512, 12-04 16:34 | RUS362's fragment already on main |
| `cli_golden::cli_golden_login_help` | #316, 11-30 19:47 | likely |

The queue was built to catch exactly this (`integrate/diagnose.rs`: rerun
the failing tests on plain main; failing there too, hold the queue with
main's suspects). It never did. **Why:** `diagnose` asks
`rerun_command` for a command that reruns only the failing tests. That
works only for a plain `cargo test` or `cargo nextest run`. For any
other command it returns `None`, and `diagnose` fails the entry
straight away. This repo's test check is `bash .aura/queue-check.sh
test`, so since the script came in (11-29), no failing test has been
rerun, on the merge or on main. All 21 were charged to the next entry
in line, and each agent spent about 23 minutes (median) on a failure
that wasn't theirs.

**Fixed by `aura/diagnose-script-checks-rus391`:** a script check is
diagnosed like a plain `cargo test`. It runs again whole on the merge
(flaky). Then it runs on plain main with `AURA_QUEUE_TIP` set to the
merge, so `queue-check.sh` covers the crates the merge did, and with
`AURA_QUEUE_TESTS` naming the failing tests, so only those run. If main
fails them too, the queue holds as a broken target with main's suspects,
and the entry goes back uncharged. Every one of the 21 failures above
would have been held that way, not charged to the entry.

Since the runner took over (12-03), direct pushes are rarer, and only
#512 came from a broken main on 12-04. The diagnosis gap is still open:
the next broken main fails every entry until someone notices.

### 4.3 Checks the agent could have run (13), and stale bases (6)

The entry's own bug, shown by the crate's tests or build on its own
branch: #207, #248, #313 (2), #314, #315, #316 (2), #319 (2), #512
(`workflows::list`), #530 (q1018, `config_boundary`: `AURA_HOME` set in a
test), #534 (q1023, two `aura-desktop` tests). Each would fail
`.aura/queue-check.sh test` run on the branch merged with main, which is
what the pre-ship check runs.

Stale bases build on the branch but not merged with a newer main: #277
(twice, `RunnerLink` methods renamed on main), #376, #381 and #382 (two
`impl`s of the same method name, one from main), #506 (main added
`TodoItem::paths`). `git_ship` merges main into the branch before
pushing, so a pre-ship check on that merge catches every stale base
except one that lands in the minutes between the ship and the queue's
run.

### 4.4 Flaky or environment-bound tests (5)

#194 (`gh` broken pipe in `forge::gh::tests`), #216 (`Text file busy`
running a fake `gh` it just wrote), #220 (`queue_runner::bench` reached
the real boxd and hit the org's quota), #320 (`max_time` timing test),
#425 (a `git` command in `snapshots::choice_tests`). Each passed on its
next try with no fix to that test. No failure was ever recorded as flaky,
because the rerun that would say so never runs (4.2).

### 4.5 Runner or infra (5)

#164 (a stale `target/b3probe` workspace member left in the worktree),
#183 (the runner's rustc 1.90 older than a crate's MSRV), #277 at 21:09
(exit 127: the config on main named `scripts/queue-check.sh`, which the
repos move had moved), #326 at 22:52 (`rust-lld: undefined hidden
symbol`, stale incremental state; `queue-check.sh` now retries a build
that fails that way), #499 (the fenced push was rejected after the
runner came back). Each was reported to the agent as its own failure
("a check failed on its merge"), and the agent re-shipped an unchanged
branch.

### 4.6 Batch interaction, app restart

Only one batch interaction is known, and not from GitHub: q964's test of
batch behavior failed only inside a batch, because the queue's checks
inherited `AURA_QUEUE_BATCH` and `AURA_QUEUE_BASE` from the runner's own
process (fixed by q975). Today's 4-entry batch (q1023 to q1026) was
**not** an interaction or a broken main: q1023 (RUS376, #534) failed the
same two tests when run on its own.

App restarts show up as stalls (the 12-minute lease stall in the
roadmap) and lost runs that go back to wait. None ended in a failure we
can see, but nothing records them outside the hub.

## 5. Are the logs and reports enough? A verdict per cause

| Cause | Can we diagnose it from the reports? | What's missing |
|---|---|---|
| Conflict | **Yes.** Files and main's commit are named. | How often the same entry conflicts again. |
| Broken main | **No, the report misleads.** It reads as the entry's failure. | The diagnosis that would hold the queue never runs (4.2). Nothing says "these tests failed on the last 3 entries". |
| Agent could have run it | **Yes.** Tests and excerpt are clear. | Nothing; the check should run before the push. |
| Stale base | **Partly.** The build error is shown, not that the branch alone builds. | "Passes on your branch, fails merged with main at X" would point the agent at main. |
| Flaky | **No.** Never detected. | A rerun (4.2), and a record of the tests that flaked. |
| Runner or infra | **Partly.** The output shows it to a reader. | It is filed as the entry's check failure, and the agent is told to fix its branch. |
| Batch interaction | **No, from outside the runner.** | A batch's failure and its bisection rounds are recorded only in the runner's tracing log and live feed. A PR gets only a pending status. |
| App restart | **No, from outside the hub.** | Lost runs and requeues by restart aren't recorded per entry. |
| Cost of any of them | **No.** | When a run started and ended is not kept per run; only per entry, for its last run. |

Three reporting bugs make the live picture worse; section 7 fixes them:

1. **A new run reads as stuck with an old run's lines.** The hub's view of
   a run takes the entry's events from its last merge step. When the
   hub's copy of the runner's feed hasn't had the new run's events yet,
   it shows the previous run's lines and "last heard" time. A run 2
   minutes old then reads as quiet for 19 minutes and stuck. The feed
   goes quiet for two reasons. When the runner restarts, its node keeps
   the old socket open after the feed ends. And the hub never drops a
   socket that has gone silent. A reconnect also replays the runner's
   backlog into the hub's feed, so lines show twice.
2. **Every landed entry is listed twice.** The hub keeps its newest 100
   finished entries in the queue file (`Limits::keep_finished`) and
   archives the rest to `merge-history.jsonl`. It also asks the runner
   for the runner's newest 100. The two sets differ: the hub has
   superseded copies the runner lacks, and it archives in queue order,
   not by time. So the runner's page holds entries the hub has archived.
   The mirror matched them only against the queue file, took each one
   back in, and the next change archived it again. Each copy shows once
   from the history and once from the file, and the history grew a copy
   every poll.
3. **Failed on the hub, merged on the runner.** A requeue on the runner
   keeps the entry's id, but the hub's mirror never updates an entry it
   has as finished ("a finish on the hub is never undone"). So the hub
   keeps showing the old failure after the entry lands, and a requeue
   sent from the hub is refused by the runner because the entry merged.

**Fixed by `aura/queue-reporting-fixes-rus391`:**

- *Stale live feed.* A run's live view takes only events from after
  the run started (`factory/live.rs` `this_run`), so a run whose own
  events haven't arrived yet reads as heard at its start. It no longer
  shows the previous run's lines and silence. The runner's node closes
  the live socket once its feed ends (`aura-node` `queue_live.rs`), and
  the hub drops a socket that brings no frame, not even a ping, for 60 s
  (`node_client/queue.rs` `LIVE_IDLE`). Either way the hub opens the
  live runner's feed again within a minute. A reopened socket's replay
  of the runner's backlog is skipped by the newest event seen per entry
  (`runner/link/live.rs` `Seen`), so no line shows twice.
- *Listed twice.* The queue file records when the newest archived
  entry finished (`QueueState::archived_through`). A finished entry the
  queue lacks that finished no later than that is not taken in again,
  from a mirror or a hand-back (`state/archived.rs`), as a cleared one
  isn't. A page also lists each id and head once, which hides the copies
  already in a hub's history (`processor/page.rs` `drop_copies`).
- *Failed on the hub, merged on the runner.* A failure of a run on the
  runner that the runner queued again since follows the runner's record
  (`state/mirror.rs` `reopened_there`). It moves to the end, as it does
  there, waits, runs and lands, and the landing is announced. A failure
  or landing of the hub's own stays final.

**Fixed by `aura/merge-queue-run-record-rus399`** (fix 4): the *batch
interaction*, *app restart* and *cost* rows above. Every run is now one
line of `merge-runs.jsonl` in the queue's folder: a single entry, a
batch, a pipeline or a tree round, each bisection round numbered, and
each run cut off by a planned stop, a crash, a restart or a stall. A
line has the run's entries, base, tested merge and landed commit, its
start, end and seconds per step, how it ended and whose fault that was.
The runner sends its newest runs on the page the hub polls, the hub
keeps a copy, and `queue_status` shows them as `recent_runs` with
`run_stats`. Section 9 says how to read them.

One more gap, found here: **the queue's commit status on PRs has been
missing since 2026-12-04 03:25 UTC.** Before that, the app's queue set
`aura/merge-queue` pending, success or failure on each head. The runner
posts comments as `cypher-asi-aura` but sets no statuses: none of its 22
failures or its landings has one. It still calls `set_status`
(`integrate/pull_request.rs`), and an error there is only a warning in
its log, so the likely cause is the GitHub App's token lacking the
"Commit statuses: write" permission. The runner's log line "Could not set
the merge queue's status" would confirm it. **Fixing it is a GitHub App
setting for the user**, not code.

## 6. What would confirm the *likely* causes

- **Broken main**: rerunning the named tests on main at the failure's
  tip. Once diagnosis works (fix 2), the queue does this on every test
  failure.
- **Batch failures and costs**: done by fix 4. Each run, batch and
  bisection round is in `merge-runs.jsonl` on the runner and its copy on
  the hub, and in `queue_status` as `recent_runs` and `run_stats`
  (section 9). Before fix 4 they were only in the runner's tracing log.
- **Missing commit statuses**: the runner's warnings, or the App's
  permission page.

## 7. Ranked fixes

Ranked by failures they would have prevented, weighted towards what
still happens now that the runner owns the queue (12-04: 16 conflicts,
3 could-have-run, 1 stale base, 1 broken main, 1 infra, and today's
batch).

| # | Fix | Prevents | Size | Who |
|---|---|---|---|---|
| 1 | **Turn on the pre-ship check**: `preship = "bash .aura/queue-check.sh test"`. A pre-ship that times out or can't run lets the ship go on with a warning; only a real failure blocks. | Could-have-run and stale base: 19 (19%), each a batch plus its split now | One config line and a small change | RUS391 (this task) |
| 2 | **Make diagnosis work with script checks**: rerun the whole check on the merge (flaky), then the failing tests on plain main, with the same crate selection (broken main: hold, name suspects). | Broken main and flaky: 26 (26%), and every future broken main | Medium: `diagnose.rs` plus a test filter in `queue-check.sh` | RUS391 (this task) |
| 3 | **Fix the three reporting bugs** (5 above) | Wrong "stuck" readings, wrong states and doubled rows | Small to medium | RUS391 (this task) |
| 4 | **A record of every run**: one JSON line per run (single, batch or bisection round) with entries, base, outcome, failing tests and step times, shown as `recent_runs` in `queue_status`. **Done** (`aura/merge-queue-run-record-rus399`, section 9). | Nothing directly; it makes batch failures, costs and flakes visible | Medium | RUS399 |
| 5 | **Only the queue pushes to main** (roadmap 3.8: a ruleset that allows only the queue's app) | The root cause of nearly every broken main | A GitHub setting | The user |
| 6 | **Give the GitHub App "Commit statuses: write"** | Missing PR statuses since 12-04 | A GitHub setting | The user |
| 7 | **Assign hot files to one member at a time** (the Postgres files, the roadmap doc) | Repeat conflicts (half of all failures) | Coordination | Coordinators |
| 8 | **File runner failures as holds, not entry failures**: a build that fails on a missing manifest, a linker symbol or exit 127 retries once on a clean cache, then holds the queue. **Done** (`aura/merge-queue-runner-failures-as-holds-rus402`, "How fix 8 works" in section 8). | Runner or infra: 5 (5%) | Small to medium | RUS402 |

Fix 1 comes before fix 2 although it prevents fewer failures overall:
it is a config line, and it prevents more of the failures still
happening (4 of 6 non-conflict failures on 12-04, plus today's batch).

## 8. Status (2026-12-04, evening)

| # | Fix | State |
|---|---|---|
| 1 | Pre-ship check | **On** (`aura/turn-on-preship-check-rus400`): `.aura/merge-queue.toml` has `preship = "bash .aura/queue-check.sh test"`. Before that, `aura/preship-check-on-rus391` made a pre-ship that times out or can't start stop blocking, and made the queue config tolerate keys it doesn't know. Timed on a warm cache: 162 s for a change to `aura-exec-merge-queue`, which checks 19 crates. Both builds that read the file include q978; see "Pre-ship builds checked" below. |
| 2 | Diagnosis for script checks | **Landed** (`aura/diagnose-script-checks-rus391`) |
| 3 | Reporting bugs: stale feed, listed twice, requeue | **Landed** (`aura/queue-reporting-fixes-rus391`) |
| 4 | Run record (`merge-runs.jsonl`, `recent_runs`) | **Needs its own member.** It spans the runner's processor, the runner API page, the node route, the hub's mirror and `queue_status`, with a protocol change both builds must share. |
| 5, 6 | Only the queue pushes main; App "Commit statuses: write" | **The user's settings** |
| 7 | Hot files to one member at a time | **Coordinators** |
| 8 | Runner failures as holds | **Done** (`aura/merge-queue-runner-failures-as-holds-rus402`); see "How fix 8 works" below. |

### How fix 8 works (RUS402)

The queue now fails an entry only for what the entry did. When the
runner's machine, its tools or GitHub can't do the work, the queue
**holds** with a reason instead, and the entry keeps its place, uncharged
(`aura-exec-merge-queue` `integrate/trouble/`):

- **Git errors.** Every git error the integrator meets is read by
  `git_trouble`. Network and GitHub errors (host not resolved, connection
  refused, reset or timed out, early EOF, RPC failed, HTTP 5xx, TLS) and
  a timed-out fetch, push or `ls-remote` hold as `forge_unavailable`
  (retry in 5 minutes). The machine's own trouble (git won't start, no
  space left, disk quota, read-only file system, out of memory, too many
  open files, a leftover `.lock`, a corrupt object, a timed-out local git
  command) holds as the new `runner` kind (retry in 10 minutes, sooner
  when main moves). A file the queue can't write in its own worktree
  folders holds as `runner` too. An error it doesn't recognize still
  fails the entry as `other`.
- **Missing branches.** A fetch that can't find the entry's branch asks
  the remote again with `ls-remote`. A branch the remote still lists is
  the runner's fetch failing: it holds. A branch the remote lacks is
  gone, and the entry fails with "branch X is gone from origin". A target
  branch the remote (or the local repo) lacks holds: every entry would
  fail the same way. A head commit missing after a good fetch still fails
  the entry (the branch was force-pushed).
- **Checks that fail the way a runner does** (it couldn't start, exit
  127, `undefined hidden symbol`, a missing or killed linker, `requires
  rustc`, no space left, a missing manifest):
  1. The check runs once more on the same merge after the incremental
     build state of its cache is removed. Passing, the entry goes on and
     its result says "build passed when run again on a clean build cache".
  2. Failing again without such a symptom, it is an ordinary failure:
     the usual report, and the diagnosis for tests (fix 2).
  3. Failing again with one, the check runs on plain main, over what the
     merge picked (`AURA_QUEUE_TIP`). Failing there too, the queue holds
     as `runner` with the symptom, main's tip and the output. Passing
     there, the entry broke it, and fails as a check failure saying it
     "fails on the merge (exit 127) and passes on main".

A held run is recorded with outcome `held` and cause `runner` or
`forge`, so `recent_runs` and `run_stats` count runner trouble apart from
entry faults. `queue_status` shows the queue's own hold as `hold` (kind,
reason, since, retry time, main's tip and the runner's output) beside
the `held` line, and the agent of a held entry is told it waits through
no fault of its own. Of the five runner failures in 4.5, #183 (old
rustc), #277 (exit 127) and #326 (linker symbol) now hold or pass on the
retry; #164 (a stale workspace member) reads as a missing manifest and
holds when main fails the same way; #499 (a rejected fenced push) was
already a hold when the lease is lost, and a network error there now
holds as `forge`.

### Pre-ship builds checked (RUS400, 2026-12-04 20:35 UTC)

A build from before q978 (`bbf34721a8`, 15:20:53 UTC) reads the config
with `deny_unknown_fields` and doesn't know `preship`. It would refuse
the file and stop the queue. Each reader of the file was checked first.

- **Cloud runner `aura-queue-8ca31cee`.** It never updates itself. The
  app's runner supervisor (`aura-app` `factory/runner/supervisor.rs`,
  `Action::Upgrade`) recycles it onto the hub's cloud build whenever
  their builds differ and no run is under way. Its `/health` reports:
  - `git_sha` `37271e947176`, which is q1001 (16:51:56 UTC);
  - `build` `7e3d8e3a1e8b80b5`;
  - `started_at` 19:01:44Z.

  `git merge-base --is-ancestor bbf34721a8 37271e947176` holds. At that
  commit, `ConfigFile` lists every key the file uses (`target`, `build`,
  `test`, `batch`, `preship`). Only the runner tests entries, so only it
  parses the checks strictly (`with_checks`).
- **Hub/app.** The hub hands machines a cloud build. It rebuilds that
  build with `scripts/build-cloud-binary.sh` from its own source tree
  whenever the build is older than the hub's executable
  (`aura-engine-cloud` `snapshots/cloud_build.rs`). The script stamps the
  tree's HEAD as `git_sha`. Three things point to an app built at q1001:
  - The hub's build (`7e3d8e3a1e8b80b5`, from the commit-tools note in a
    cloud agent's turn) is the runner's digest.
  - A node the hub installed at 20:29 UTC reports `git_sha`
    `37271e947176` too.
  - At 15:49 UTC the hub's build was still q977 (`ffb803bc8c8b`,
    `merge-queue-roadmap.md`), so the app was rebuilt from a tree at
    q1001 after that.

  The desktop app's own `app.git` boot record can't be read from a cloud
  machine. That gap is safe: with the runner on, the app reads the file
  only through `target_in`/`resolve_target`, which fall back to `main`,
  this repo's target, if they can't parse it.

**Still to do (the user):** both builds are on q1001, which is older than
q1050 (`aura/preship-check-on-rus391`). On them, a pre-ship that runs past
30 minutes or can't start still blocks the ship instead of warning, and a
key newer than q1001 would still be refused. Rebuilding the desktop app at
q1050 or later fixes both. The hub then rebuilds its cloud build, the
supervisor moves the runner onto it, and nodes update before their next
turn. Until then, `AURA_PRESHIP=0` skips the check on a machine that
can't build. If the runner ever refuses the file, revert the `preship`
line through the queue: a file without it parses on every build.

**Checked after it landed.** The line landed as q1062. The runner then
tested and landed q1063 on top of it (q1063's first parent is q1062's
merge), so it reads the new file. Its `/health` still answered on the same
build. The next ship from a cloud agent (`aura/preship-check-verified-rus400`,
a docs-only change) ran the pre-ship step before pushing: `git_ship`
answered with the check's result in its `preship` field, and the output
went to `aura-preship.log` in the checkout's git directory.

## 9. Decisions

- **Rate denominator**: failures over failures plus landed PRs, each
  failed run counted. Distinct PRs (61 failed, 363 landed) are given
  beside it.
- **"Real bug caught" vs "could have run"**: every entry-caused failure
  here would have failed the queue's own check run on the agent's branch
  merged with main. So the "real bug caught" row is 0 and they are all
  "could have run". With the pre-ship check on, a failure in the queue
  that is the entry's own bug means main moved in between (stale base)
  or the check differs from the pre-ship.
- **Pre-ship command**: `.aura/queue-check.sh test`. Its build overlaps
  the tests' compile, so the build check adds nothing. It checks only the
  crates the branch can break, as the queue does.
- **Pre-ship timeout or failure to start**: the ship goes on with a
  warning. The queue still gates every landing, and a machine that can't
  build shouldn't stop an agent from shipping. Only a check that ran and
  failed blocks.
- **The `preship` line waits for the builds**: the pre-ship code reached
  main only with q978 (2026-12-04 15:20 UTC), and a hub or runner built
  before it refuses the whole config file for the unknown key. Since
  the file is read from main, the revert couldn't land through the
  queue either. So the first ship makes the config reader tolerate keys
  it doesn't know (refusing only near-typos) and makes a pre-ship that
  times out non-blocking; the one-line `preship` change follows once
  someone who can see the runner's and the app's builds confirms both
  include q978. **Done:** both were on q1001, and the line is on
  (section 8, "Pre-ship builds checked").
- **Broken main and direct pushes**: the queue's side is diagnosis
  (fix 2); stopping direct pushes is the user's call (fix 5).
- **Conflicts** are not runner code: the queue already names the files.
  The fix is in how work is assigned (fix 7).
- **Run record size**: built by its own member (RUS399) as fix 4. It
  rides on the runner's existing page rather than a new endpoint, so the
  node needs no change and an older hub or runner just sees no runs.
- **A failed batch's cause is `batch`**, not its culprit's: the rounds
  that narrow it down carry the culprit's own cause. Since fix 8 the
  runner's trouble is a hold (`held`/`runner` or `forge`), so a
  `FailureKind::Other` left is an error the queue doesn't recognize, and
  stays `other`.
- **Fix 8: what "a clean cache" means.** Only the incremental build
  state is removed before the retry, not the whole build cache. Stale
  incremental state is the known linker cause (#326), and wiping the
  whole cache would make each retry a cold build of the workspace.
- **Fix 8: main decides after a second symptom.** A failure that still
  looks like the runner's after the retry is compared against plain
  main: failing there holds, passing there fails the entry. That keeps an
  entry that really breaks the build (deletes a manifest, calls a
  missing script) from holding the queue forever, without a per-entry
  cap that would fail entries during a long runner outage.
- **Fix 8: retry times.** A runner hold tries again after 10 minutes, or
  as soon as main moves; a forge hold keeps its 5 minutes.
- **Fix 8: timeouts stay entry failures.** A check or run past its time
  limit may be the entry's own hung test, and a hung check is not run
  again. A timed-out *git* command is trouble: the network's for a
  fetch, push or `ls-remote`, the runner's for a local one.
- **Fix 8: crash and stall recovery is unchanged.** Those runs already
  go back to wait (`interrupted`/`restart` or `stall`). Failing an entry
  after `max_attempts` interruptions stays as the guard against an entry
  that crashes the runner.
- **Fix 8: only listed markers hold.** An unknown git error still fails
  the entry (`other`), so a new kind of entry fault can't block the
  queue; a marker is added when a runner failure is found filed as
  `other`.
- **Fix 8: new hold kinds are tolerated.** `HoldKind` reads a kind it
  doesn't know as `unknown`. A hub older than this change can't read a
  `runner` hold, but the supervisor runs the runner on the hub's own
  build, so the hub is never the older one.
- **No `feed_heard_at` in `queue_status`**: with runs counted from their
  own start and dead sockets dropped within a minute, a silent feed
  already reads as a quiet run beside a fresh `runner_heard_at`. An idle
  feed has no events to time, so a separate feed clock would mislead.
- **Archived entries kept out by time, not by reading the history**: the
  mirror is pure state code, and a time mark is how a clear already
  keeps entries out. A runner entry that finished before the newest
  archived one and that the hub never had is history either way.
- **UI code**: the QUEUE tab's live view and list belong to RUS388 and
  RUS387. The fixes here are on the data side: the feed, the mirror and
  `queue_status`.

## 9. Reading the run record

**Where it is.** `merge-runs.jsonl` sits in the queue's folder, next to
`merge-queue.json` and `merge-history.jsonl`
(`<git-common-dir>/aura/`). On the runner it holds the runner's own
runs; on the hub it holds a copy of the runner's (each naming the runner
in `by`) and any run the hub made itself while it held the lease. Past
8 MiB it is cut to its newest 4 MiB, a few thousand runs.
`queue_status` reads the newest 50: `recent_runs` lists the newest 10
(`runs` asks for up to 50), and `run_stats` counts all 50.

**One line per run** (`aura-exec-merge-queue` `runs/`):

| Field | Meaning |
|---|---|
| `seq`, `by` | Its number in the file that recorded it; the runner that ran it on a mirrored copy (`runner:<machine>`). `queue_status` shows `r<seq>`. |
| `kind` | `single`, `batch`, `pipeline` or `tree`. |
| `round` | 1, 2, ... while a failed batch is narrowed down; absent otherwise. |
| `entries` | Each entry's id, branch, head, PR and attempt. |
| `base`, `merge`, `landed` | The target's tip it merged onto, the commit its checks ran on, the target after it landed. |
| `started_at`, `ended_at`, `took_ms`, `steps` | Its times, and each step's (merge, build, test, land) start, end and pass. A run whose target moved mid-check keeps its last attempt's steps. |
| `outcome` | `landed`, `partly` (a pipeline's front landed, a later batch failed), `failed` (an entry run alone), `split` (a batch failed and is narrowed down), `requeued` (back untested), `held`, `interrupted` (cut off). |
| `cause` | See below. |
| `tests`, `files`, `reason` | The failing (or flaky) tests and conflicted files, at most 10 each; the reason's first line. |
| `output` | The end of what the failed step printed: a check's output (a test's assertion once diagnosed), or what held the queue. At most 30 lines and 4,000 characters; absent when it printed nothing, and on records from before it was kept. `queue_status` lists its last 1,500 characters. |

**Causes**, and what to do about each:

| Cause | Means | Look at |
|---|---|---|
| `clean` | Nothing went wrong. | |
| `flaky` | Landed after its failing tests passed when run again; `tests` names them. | The tests, if they recur. |
| `entry` | The entry broke tests that pass on main (the diagnosis ruled out a flake and a broken main). | The agent; the pre-ship check (fix 1). |
| `conflict` | The entry conflicts with main. | Assignment of hot files (fix 7). |
| `batch` | A batch's combination failed. Its rounds follow it. | The rounds. |
| `target_broken` | Main fails the tests on its own; the queue holds. | Direct pushes (fix 5). |
| `forge`, `lease` | GitHub refused or couldn't be reached (`held` when the network failed, fix 8); another queue held the lease. | GitHub, the runner's login. |
| `timeout`, `stall` | The run passed its time limit; a step stalled past its limit. | The runner's machine. |
| `restart`, `runner` | Cut off by a stop, restart or crash of the queue's process; by a stop for trouble (the machine watchdog). `held`/`runner`: the runner's machine or tools couldn't do the work (fix 8); `reason` names it. | Deploys, the watchdog, the runner's machine. |
| `cancelled` | A person cancelled it. | |
| `other` | Anything else: a git error the queue doesn't recognize, a branch gone from the remote, a target that kept moving. | The reason; a runner failure here needs a marker in `integrate/trouble/`. |

**A batch failure reads in order.** Oldest first, a 4-entry batch whose
third entry is bad reads: `batch` `split`/`batch` (4 entries), then
`single` round 1 `landed`/`clean` (or a smaller `batch` round), round 2
`landed`, round 3 `failed`/`entry` naming the culprit, then the next
run without a round. The cost of the failure is the `split` run plus
every run with a `round`, in `took_ms`.

**Measuring it.** `run_stats` gives `runs`, `since`, `failed` (failed,
split or partly), `not_clean`, and `by_outcome`, `by_cause` and
`minutes_by_cause` over the last 50 runs. For the whole file, on the
runner or the hub:

```sh
f="$(git rev-parse --git-common-dir)/aura/merge-runs.jsonl"
# Runs and minutes per cause
jq -s 'group_by(.cause) | map({cause: .[0].cause, runs: length,
  minutes: (map(.took_ms) | add / 60000 | floor)})' "$f"
# Failure rate: runs that failed (alone or as a batch) over all runs
jq -s '(map(select(.outcome == "failed" or .outcome == "split" or .outcome == "partly")) | length) / length' "$f"
# Every bisection round with its batch, newest last
jq -c 'select(.round != null or .outcome == "split") | {seq, kind, round, outcome, cause, entries: [.entries[].id]}' "$f"
```

## Appendix: each check failure

| PR | When (UTC) | Branch | Cause |
|---|---|---|---|
| #164 | 11-29 01:41 | improve-the-software-factory-rus207 | infra: stale workspace member in the worktree |
| #183 | 11-29 02:37 | import-gateway-rus202 | infra: runner rustc too old |
| #194 | 11-29 04:36 | software-factory-rus197 | flaky: `gh` broken pipe |
| #207 | 11-29 05:07 | test-ship-rus210 | own: changelog fragment |
| #216 | 11-29 06:00 | fewer-merge-conflicts-rus204 | flaky: text file busy |
| #220 | 11-29 06:22 | queue-runner-hub-wiring-rus209 | environment: test reached boxd |
| #248 | 11-29 10:54 | tasks-like-members-2-rus200 | own: `plan_row` test |
| #277 | 11-29 21:09 | repos-move-rus206 | infra: moved check script, exit 127 |
| #277 | 11-29 21:18, 21:24 | repos-move-rus206 | stale base |
| #313 | 11-30 06:02 | postgres-phase-5-stores-integration-rus209 | own |
| #314 | 11-30 06:06, 06:09 | postgres-memories-copy-2-rus205 | broken main: fragment |
| #314 | 11-30 17:56 | postgres-memories-copy-2-rus205 | own |
| #315 | 11-30 18:38 | postgres-shadow-default-rus205 | broken main: fragment |
| #313 | 11-30 18:42, 18:44 | postgres-phase-5-stores-integration-rus209 | broken main: fragment |
| #315 | 11-30 18:48 | postgres-shadow-default-rus205 | own |
| #313 | 11-30 18:57 | postgres-phase-5-stores-integration-rus209 | own |
| #316 | 11-30 19:01 | zos-fallback-pricing-rus211 | broken main: fragment |
| #316 | 11-30 19:19, 19:21 | zos-fallback-pricing-rus211 | own: build |
| #316 | 11-30 19:47 | zos-fallback-pricing-rus211 | likely broken main: `cli_golden` |
| #319 | 11-30 20:26, 20:29 | integration-secrets-as-stored-rus204 | own: `status_line` test |
| #320 | 11-30 23:38 | make-main-pass-its-checks-rus212 | flaky: timing |
| #322, #324 | 12-01 18:44, 18:52 | | broken main: `cli_golden` |
| #326 | 12-01 22:52 | faster-queue-checks-2-rus202 | infra: stale incremental, linker |
| #326, #327, #328, #327 | 12-01 23:12 to 23:38 | | broken main: `router::tests::moves` |
| #333, #334 | 12-02 05:35, 05:40 | | broken main: `shell::pointer::tests::lists` |
| #363, #366 | 12-02 20:36, 20:45 | | broken main: `cli_golden` |
| #381, #376, #382 | 12-02 21:41 to 21:44 | | stale base: build |
| #425 | 12-03 17:50 | render-r2-r4-without-a-live-key-rus275 | environment: `git` in a test |
| #438, #440, #441 | 12-03 23:48 to 23:57 | | broken main: `push_auth` |
| #499 | 12-04 15:27 | verify-the-queue-runner-came-back-rus34x | infra: fenced push rejected |
| #506 | 12-04 16:03 | task-todos-not-updating-when-completed-2 | stale base: `TodoItem::paths` |
| #512 | 12-04 16:34 | left-panel-tabs-in-line-search-rus360 | broken main: fragment |
| #512 | 12-04 16:39 | left-panel-tabs-in-line-search-rus360 | own: `workflows::list` |
| #530 | 12-04 18:37 | faster-graceful-shutdown-rus372 (q1018) | own: `config_boundary` |
| #534 | 12-04 19:15 | files-tab-full-labels-rus376 (q1023) | own: two `aura-desktop` tests |
