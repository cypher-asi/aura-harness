# Merge queue roadmap: one owner, cloud supervision, runners as a tree

A review of the merge queue runner as it stood on 2026-12-04 (main at
`1d59c72`, after q874), and where it should go next. It builds on
[merge-queue-runner.md](merge-queue-runner.md), the design of the runner,
the lease and batching, and doesn't repeat it.

The short version: **stop running two queues.** The cloud runner keeps a
full queue and processor, and the app on the user's computer keeps a
second one. About 4,350 lines (5,000 with the parts of the status code
and node routes that would shrink) exist only to keep the two in step.
Most of the last week's incidents are the two copies disagreeing. With
the runner as the only owner, that code goes, the incident types go with
it, and the queue gets the base it needs for several runners at once.

The guarantee doesn't change at any step: **the target only ever moves
to a commit every check passed on, with one fenced push, and no entry is
lost or landed twice.**

Where this doc says *likely*, the cause couldn't be confirmed from git
and the code alone; it names what would confirm it (usually the runner's
`merge-history.jsonl`, which lives on the runner's disk).

## 1. How it works today

```mermaid
flowchart LR
  subgraph App["App (user's computer)"]
    P[agent push] --> HQ[hub MergeQueue<br/>merge-queue.json]
    HQ -->|forward, resend| L[RunnerLink]
    L -->|poll: mirror| HQ
    S[supervisor ladder] -->|recycle, hand back| CH[CloudHub]
    HQ -. gate open .-> HP[hub Processor]
  end
  subgraph Runner["Runner machine (boxd)"]
    N[aura-node /v1/queue/*] --> RQ[runner MergeQueue + Processor]
    RQ --> W[worktree + warm cache]
  end
  subgraph GitHub
    M[refs/heads/main]
    LR[refs/aura-queue/lease]
    PR[PRs, aura/* branches]
  end
  L <--> N
  RQ -->|fenced push: main + lease| M
  RQ --> PR
  HP -->|fenced push| M
```

A push lands in the app's queue file first (the journal), is forwarded
to the runner with the app's id (`RunnerLink::forward`,
`EnqueueRequest.id`), and is resent on every poll until the runner has
it. The runner tests and lands it while it holds the lease. Every poll
(`BUSY_POLL`, 15 s) mirrors the runner's page into the app's queue
(`QueueState::mirror`), and the QUEUE tab and the agents' notices read
the app's copy. The app's own processor stays behind a takeover gate
that opens only when the runner is stopped or handed back.

### Who owns what

| State | App copy | Runner copy | GitHub | How it drifts |
|---|---|---|---|---|
| Entries | `merge-queue.json` (journal + mirror) | its own `merge-queue.json` | open PRs, `aura/*` heads | Two writers; reconciled by `state/mirror.rs`, `state/import.rs` (newest `updated_at` wins) |
| Entry ids | own `next_seq` | own `next_seq` | `(qN)` in merge subjects | A runner on a fresh disk counts from q1: main has `(q1)`, `(q6)`, `(q8)`, `(q12)` to `(q18)` between q781 and q874, and hub q851 landed as runner q56. Patched by `state/naming.rs`, `match_ids` |
| Running entry | mirrored, `tested_by` set | the real run | none until the push | A landing the runner never reported stays "testing" on the app: `processor/landed.rs` (q824) |
| Landed or not | entry status | entry status | head reachable from main | The only copy that can't be wrong is GitHub's |
| Manual hold, history clear | app is the record | pushed each poll (`link/pause.rs`) | none | Lost on a lease swap without the push-back |
| Lease | `RemoteLease` with a gate | `RemoteLease` | `refs/aura-queue/lease` | An earlier app run's live lease blocks for 12 min: `lease/stale.rs` |
| GitHub credentials | app's login | boxd secret | | Two queues of one repo replaced each other's token: the 401s |
| Runner spec and build | `RunnerHook`, ladder in `merge-queue.runner.json` | `merge-queue-runner.json` in the node's data folder (item 4) | | A rebooted node starts its runner from the kept spec; before item 4 it had none until the app called `POST /v1/queue/start` |
| Live feed, run logs | relayed | `live/`, run logs | | Display only; a watch's first part restarts the UI's copy ([merge-queue-runner.md](merge-queue-runner.md) §4, "A merge in full, live") |
| Postgres copy | `aura-store-shadow` `merge_queue` | none | | A third copy, of the app's file only |

### Lease, watchdog and heal

The lease is a ref on the remote (`lease.rs`): changed only by
compare-and-swap (`--force-with-lease`), and every landing is one atomic
push of main plus a lease renewal (`RemoteLease::push_fenced`). A queue
that lost the lease can't move main, whatever its clock says. That part
is sound and stays.

Every timer, in one place:

| Timer | Value | Where | What it does |
|---|---|---|---|
| Lease ttl / skew | 10 min / 2 min | `lease.rs` `LeaseTimes` | An expired lease may be taken 12 min after its last renewal |
| Renewal | every 60 s | `processor/lease.rs` `RENEW` | Polled beside the run since q824; never waits on a landing push since item 5 |
| `RENEWAL_STALL` | 10 min | `processor/watchdog.rs` | A renewal stuck that long cuts the run off (RUS308, q871); a backstop since item 5 |
| Machine watchdog `RESTART_AFTER` / `PING_EVERY` | 6 min / 20 s | `aura-node` `handlers/cloud/queue_watchdog` | A lease call pending that long stops the runner and exits the node (75) for systemd to restart (3.1) |
| systemd `WATCHDOG_USEC` | 2 min | same, sent by the node | No ping that long: systemd kills and restarts the node |
| `Limits::stall` | 30 min | `processor.rs` | A non-check step that long is cut off |
| `Limits::entry_timeout` | 3 h | `processor.rs` | Checks |
| `Limits::max_attempts` | 3 | `processor.rs`, `state.rs` `recover` | "interrupted 3 times while merging" |
| `Limits::queued_ttl` | 24 h | `processor.rs` | Waiting entries expire |
| Git calls | 5 min | `config::GIT_TIMEOUT` | Killed on timeout |
| gh calls | `FORGE_TIMEOUT` | `forge/gh.rs` | |
| ~~Settle after a branch push~~ | ~~about 30 s~~ | ~~`integrate/settle.rs` (RUS305, q864)~~ | Gone with item 5: nothing is pushed to the PR branch |
| Runner start in node | 60 s | `runner.rs` `START_LIMIT` | |
| Node client start / restart | 90 s / 2 min | `hub/node_client/queue.rs` | |
| Whole start or recycle from the app | 60 min | `hub/queue_runner.rs` `START_TIMEOUT` | Awaited inline in the app's runner loop |
| `SILENT_AFTER` / `IDLE_AFTER` / `RUN_AFTER` | 3 min / 5 min / 3 h 15 min | `factory/runner/supervisor.rs` | Trouble signals |
| `RECYCLES`, `RECYCLE_WAIT` | 2, 5 min each | same | Then the machine is replaced (P8a; was: hand back to the app) |
| `REPLACE_EVERY` | 1 h | same | Least time between replacements (P8a; replaced `CLOUD_AGAIN_AFTER`) |
| `UPGRADE_EVERY`, drain hold | 6 h, 2 min | `supervisor.rs`, `update.rs` | Busy runner drained, then recycled; once per hub build, the 6 h only for a build that didn't take |
| Runner GitHub scan | 5 min | `runner/scan.rs` `RUNNER_SCAN_EVERY` | Open PRs only |

Every external call already has a time limit. The wait that is too
long is the app's 60-minute inline start (the poll and the supervisor
stop meanwhile). The lease lock held across a network push (bounded
only by the 5-minute git timeout) went with item 5.

### The incidents, traced

| Incident | Root cause | Patch added |
|---|---|---|
| q808 vs q15, q851 as q56 | Two id counters | `state/naming.rs`, `match_ids`, `EnqueueRequest.id` |
| Every entry "queued" while one was under test | The app showed its copy, not the run | `tested_by` in the mirror |
| q824 landed, never reported | The app waits for the runner's word | `processor/landed.rs` `settle_landed_runs` |
| q824, q844 hang after push | Renewal and push share the lease's lock | Polled side by side; `RENEWAL_STALL` (RUS308); fixed by item 5 (RUS312): the lock isn't held across the push; a renewal that stalls on anything else restarts the node at 6 min (3.1) |
| 12-minute stall after an app restart | The app held its own old lease | `lease/stale.rs` |
| 401s | Two queues of one repo, each rewriting the token | One queue per repo (RUS292) |
| "interrupted N times while merging" | Planned stops count as crashes | Planned stops put the run back uncharged (3.3, RUS313) |
| q874 merged three times on one main | A retry after the unfenced push of the tested merge onto the PR branch merged that merge again (confirmed, 3.4) | Fixed by item 5 (RUS312): main only is pushed |
| q883 merged twice on one main | The same nesting, by a runner still on a build from before q881 (3.4) | Upgrade the runner; a queue-made branch tip is now unwrapped, and every merge is rebuilt the same (3.4, RUS318) |
| Stalls needing Stop | Healing only runs in the app | ENG22's heal (q866), RUS308's drain; the node restarts itself under systemd (3.1) |

Five of the ten are the two queues disagreeing.

## 2. Simplify: the cloud runner is the only owner

Ranked by payoff against cost. Steps 2.1 to 2.3 are mostly deletions.

### 2.1 GitHub is the journal (high payoff, low cost)

The runner already scans open PRs (`QueueRunner::scan_github`, every
5 min). Make a push the enqueue: each poll, the runner lists the
`aura/*` branch heads with one `git ls-remote origin 'refs/heads/aura/*'`
and queues any head it hasn't seen, through the same rules `scan.rs`
applies to PRs (skip running branches, skip heads the queue made). A
`git_ship` push has no PR until the queue opens one, which is why the
branch list is needed and the PR list isn't enough.

Then a push can't be lost even while the app is closed, and the app's
call to the runner becomes an optional wake-up that only makes it
sooner. Removes: `RunnerLink::forward`'s journal role and the resend on
every poll.

**Done** (work item 1, q877): `scan/branches.rs` and `runner/intake.rs`,
every 30 s while the runner holds the lease. The forward and the resend
stay as a wake-up until 2.3 removes them.

### 2.2 Entries are named by content (high payoff, low cost)

Everything already matches entries on `(branch, head)`
(`QueueState::import`, the scan, the mirror). Make that the key and let
the runner alone hand out the display number (`q830`). Removes
`state/naming.rs` (144 lines), `RunnerLink::match_ids`,
`EnqueueRequest.id`, and the id juggling in `runner/act.rs` and the run
logs. The runner's `next_seq` must survive a new disk: seed it from the
highest `(qN)` on main's first-parent history at start. Each landing
commit also gets a trailer, `Aura-Queue-Entry: q874 <branch> <head>`, so
a landing names its entry even when no queue file does.

**Half done** (work item 2, branch `aura/runner-only-entry-ids-rus315`):
the runner alone hands out ids, seeded from main at start, and every
merge commit carries the trailer. `EnqueueRequest.id`, `enqueue_as`,
`match_ids` and the hub's renaming of the runner's entries are gone;
`state/naming.rs` now holds the hub's side, taking the runner's names
(`take_name`). The hub still keeps a mirror with provisional ids, and the
act and log translation by `(branch, head)` stays, until 2.3 deletes the
mirror.

### 2.3 The app is a read-only view (highest payoff, medium cost)

`RunnerLink::poll` becomes "fetch `RunnerPage`, render it". No
`MergeQueue` with a gated processor on the app side for a repo with a
runner. Actions (requeue, cancel, hold, clear) are calls to the runner,
which keeps the manual hold and the history clear in its own queue file.

Removes, with tests (line counts today):

| File | Lines |
|---|---|
| `aura-exec-merge-queue/src/state/mirror.rs` + `mirror/tests.rs` | 551 |
| `src/state/import.rs` | 169 |
| `src/processor/import.rs` | 189 |
| `src/processor/landed.rs` | 179 |
| `src/runner/link.rs` (most of it), `link/pause.rs` | 647 |
| `src/lease/stale.rs` | 56 |
| `tests/it/runner_mirror.rs`, `runner_link.rs`, `runner_hub.rs` (most) | 857 |
| `aura-app` `factory/runner/supervisor.rs` + tests, `ladder.rs`, `facts.rs` (after 3.1) | 657 |

Plus the takeover gate (`RemoteLease::with_takeover_gate`),
`FALLBACK_MISSES`, `hand_back`, and the node's `/v1/queue/handoff` and
`/v1/queue/release` routes. The agents' notices and the
`aura-store-shadow` copy read the runner's page (or, in 4.4, the
coordinator's store) instead of the app's file.

**Partly done** ([aura-in-the-cloud.md](aura-in-the-cloud.md) P8a):
`FALLBACK_MISSES`, the supervisor's hand-back and `CLOUD_AGAIN_AFTER` are
gone, a broken runner is replaced by a fresh machine, and the app runs no
processor while the runner owns the queue. The gate, `hand_back` and the
`handoff` and `release` routes stay for the user's explicit local mode
(2.4, [cloud-outages.md](cloud-outages.md)). Deleting the mirror for a
page-only view is P8b.

### 2.4 Local landing is a mode, not a fallback (decision, low cost)

A repo without GitHub or a boxd key keeps the local queue exactly as
today: same `MergeQueue`, same `Processor`. A repo with a runner never
switches to landing on the user's computer on its own; the last resort
for a broken runner is a fresh runner machine (3.1) or a standby taking
the lease (4.3). See Decisions. **Done** (P8a): the user's explicit
`/local` or Stop is the one way such a repo lands here.

### 2.5 Smaller simplifications

- **Done (item 5, RUS312): land main only; stop pushing onto the PR
  branch.** `test_and_merge` in `integrate/pull_request.rs` (and the
  batch's `land_chain`) pushed the tested merge onto the PR's branch
  (`push_to_branch`, unfenced), waited for GitHub to show it
  (`integrate/settle.rs`, up to about 30 s), then pushed main. GitHub
  marks a PR merged whenever its head commit is reachable from the base,
  and the tested merge has the head as its second parent, so the branch
  push wasn't needed for that. Confirmed on this repo rather than a
  scratch one: PR #415's head `48397a4` was never main's tip, only the
  second parent of the queue's merge `32e7815`, and GitHub shows it
  merged by that commit. `push_to_branch` and `settle.rs` are gone; the
  PR is read once and must be open at the tested head. Each attempt now
  merges the agent's own head, so a retry can't nest (3.4).
- **Done (item 5, RUS312): the lease's lock isn't held across the
  push.** `push_fenced` (`lease/fenced.rs`) takes the cache lock to
  prepare the renewal, lets go of it while git talks to GitHub, and
  takes it again to record how the push went, only if the cache still
  names the lease it pushed from. A second lock, `pushing`, is held for
  the whole push; a claim only tries it and, while a push is under way,
  answers from the cache without touching the remote, so it never waits
  and never swaps the lease under the push's compare-and-swap. The
  remote compare-and-swap is the fence: a lease taken while the push was
  in flight makes the remote refuse the whole atomic push (`cannot lock
  ref 'refs/aura-queue/lease'`), read as `Fenced::NotOwner`. Removes the
  deadlock class of q824 and q844; `processor/watchdog.rs` stays as a
  backstop until this is deployed everywhere.
- **One configuration for the runner.** `RunnerSpec` is saved on the
  machine's disk with the queue (3.1), so a start needs no app.

## 3. Resilience: recovery doesn't depend on the user's computer

Ranked by how likely the failure is and how much it costs when it
happens.

### 3.1 Supervision moves onto the machine (likely, high cost today)

**Failure.** A stuck runner is recovered only while the app is open,
because the recycle ladder runs in `aura-app` (`factory/runner/
supervisor.rs`). The node is started with `nohup aura run ... &`
(`aura-engine-cloud/src/snapshots/mod.rs`) and nothing restarts it; the
runner starts only when the app calls `POST /v1/queue/start`.

**Fix.** The lease is already the heartbeat. Run the queue under the
machine's process supervisor: a systemd service with `Restart=always`
and `WatchdogSec=`, the queue pinging the watchdog after each successful
lease renewal, so a renewal that stalls restarts the process. The saved
`RunnerSpec` starts it at boot. If boxd machines don't run systemd (to
confirm), a restart loop in the machine's start script with a heartbeat
file does the same.

**Confirmed: boxd machines run systemd.** A machine of the base image
(checked on 2026-12-04) runs Ubuntu 24.04 with systemd 255 as PID 1,
`systemctl is-system-running` says `running`, boxd's own agent daemon
is `boxd-agentd.service`, and the machine's user has passwordless
`sudo`. So the start-script loop isn't built.

**First half, done (work item 4).** The node keeps the spec it was
started with (`runner/saved.rs`, `merge-queue-runner.json` in its data
folder, `/var/lib/aura`) and starts the runner from it when it starts
(`handlers/cloud/queue_boot.rs`), taking the runner's slot before it
serves so a start from the app waits and gets the same runner. A
release drops the spec. The hub makes a runner machine's node the
systemd unit `aura-node.service` (`aura-engine-cloud`
`queue_runner/boot.rs`) before its resize, so a reboot, a wake or a
crash of the node starts it again, and the runner with it, with no app.
A machine without systemd gets no unit and keeps the background start.

**Second half, done: the machine's watchdog.** Since item 5 a renewal
no longer waits for a landing push, so a stall now means something else
holds the lease call (a git call stuck past its own timeout, a wedged
runtime); whatever it is, the machine recovers. The queue times every
lease call on one `Watch` (`processor/watchdog.rs`, now queue-wide:
renewals beside a run and claims between steps), read by
`MergeQueue::renewal_waited` and `QueueRunner::renewal_waited`. On a
node systemd started (`NOTIFY_SOCKET` set), `handlers/cloud/
queue_watchdog` looks every 20 s. While no lease call has waited 6 min
(`RESTART_AFTER`) it sends `WATCHDOG=1`; at 6 min it logs the stall,
stops the runner (`QueueRunner::stop_for_trouble`, at most 45 s: the spec is kept
and the lease isn't given up) and exits with 75, a failure, so
`Restart=on-failure` starts the node 5 s later and the boot resume
starts the runner, which renews the lease as the same owner. Only a
call still pending counts, as in RUS308's rule. 6 min is past git's
own 5 min timeout and leaves 3 to 4 min of the lease's 10 min ttl for
the restart. The node turns systemd's watchdog on itself
(`WATCHDOG_USEC`, 2 min) once it pings, so a node wedged as a whole is
killed and restarted too, and an older node under the new unit, which
never pings, isn't. The unit only gains `NotifyAccess=main`. No GitHub
is polled. Tests: `a_stalled_renewal_stops_the_runner_and_restarts_the_node`,
`a_healthy_renewal_is_pinged_and_never_restarted` (aura-node), and
`processor/lease/tests/waited.rs` (a stuck renewal or claim shows its
wait, a healthy queue none).

The watchdog's restart uses up one of the running entry's attempts: it
stops the runner through `QueueRunner::stop_for_trouble` (RUS313), not
the uncharged `QueueRunner::stop` of 3.3, because it is a recycle for
trouble (see 3.3). The unit stops the node with `SIGTERM`, then
`SIGKILL` after 30 s (`TimeoutStopSec=30`); a `SIGTERM` from a stop of
the unit is a planned stop and costs no attempt (3.3).

### 3.2 The queue is its own process (likely, medium cost)

**Failure.** The runner sits in `aura-node`'s `state.queue` behind one
mutex, so a hung start blocked every queue route. That is where
`START_LIMIT`, `/v1/queue/restart`, the stop-then-abort logic and the
"hibernate the machine to unstick it" recycle came from.

**Fix.** A separate `aura queue serve` process (same crate, same
routes, its own port). A restart is a process restart;
`Processor::recover` already makes that safe at any point. An upgrade is
"drain, swap the binary, restart", done on the machine, with no app
coordinating it. Removes the recycle-by-hibernation path and the 60-min
inline start in the app.

### 3.3 Planned stops don't use up attempts (done)

**Failure.** `claim` adds one to `attempts` (`state.rs`) and `recover`
fails the entry at 3. A recycle, an upgrade, a hibernation or an app
restart is charged the same as a crash, so entries fail as "interrupted
3 times while merging" with nothing wrong with them.

**Fix (done, RUS313).** A cancel of `MergeQueue::run` is a planned stop.
The loop puts its own runs back uncharged
(`QueueState::put_back_stopped`, `state/stop.rs`) and saves that before
it lets go of the processor lock (`processor/stop.rs`,
`processor/supervise.rs`). That saved put-back is the clean stop marker:
a run still marked running at the next start had no clean stop (crash,
kill, abort after the runner's 30 s `STOP_WAIT`, panic, stall cut-off)
and `recover` charges it as before. A run in git or GitHub work when the
stop comes (fetching and merging, landing) goes on for up to
`STOP_GRACE` (20 s), until it ends or its checks start: a landing push
under way is recorded merged instead of redone, and no git call is
killed half way with a ref still locked (which, in testing, left the
next runner unable to take the lease or fetch). Checks are dropped at
once. A run cut off anyway is found on the target by its next run. Who
stops cleanly now:

- The runner's `stop`, `restart` (`/v1/queue/restart`) and `release`
  (`/v1/queue/release`, the app's hand-back) already cancel and wait.
- A node told to shut down (SIGTERM, as systemd sends when
  `aura-node.service` stops, or Ctrl-C) stops its hosted runner beside
  its server's drain (`RouterState::stop_queue_runner`, at most 27 s, so
  it ends before systemd's kill at 30 s).
- The app stops its own processors at quit, within the turns' shutdown
  grace (`factory/service/stop.rs`, `lifecycle.rs`).

Tests: three clean stops in a row leave the entry queued with attempts
0 and it then lands with attempts 1 (`state/stop.rs`,
`processor/stop/tests.rs`, `tests/it/runner.rs`, the node's and the
app's own); after them, three crashes still fail it; an abort still
counts; a landing under way at a stop is recorded merged; a merge under
way runs on to its checks, then waits uncharged.

A watchdog restart (a lease call stuck 6 min, 3.1) is a trouble recycle
and is charged one attempt, so an entry that keeps hanging the lease
still fails after three; it stops through `stop_for_trouble()`, not the
uncharged `stop()` (`QueueRunner::stop_for_trouble`,
`MergeQueue::charge_next_stop`, `QueueState::put_back_charged`). Its
grace for git work under way is the same. Tests: a stop for trouble
costs one attempt and three fail the entry (`state/stop.rs`,
`processor/stop/tests.rs`, `tests/it/runner.rs`), and the node's
watchdog stop leaves the entry queued with attempts 1
(`tests/queue_watchdog.rs`).

**Locks a crash left (done, RUS319).** A crash, a `SIGKILL`, an abort or
a stall cut-off still kills git half way, and git's `*.lock` files stay:
the next fetch of that ref failed the entry ("cannot lock ref"), and a
locked lease ref kept the runner from its lease. `Processor::recover`,
which runs at every processor start and after a stall cut-off, first
clears them (`stale_locks.rs`), once no git process works in the repo.
Test: `runner_crash::a_runner_killed_mid_fetch_leaves_a_lock_the_next_one_clears`
kills a runner while its fetch holds `refs/aura-queue/entry.lock`; the
next runner on the same disk lands the entry with attempts 2, the
crash's and the landing's (without the cleanup it never lands).

### 3.4 Every landing step can be resumed (done, RUS318)

**Failure.** The landing wasn't idempotent. After the tested merge was
pushed onto the PR branch, a retry merged main into the queue's own
earlier merge. q874 shows three nested merges of one branch on the same
main `40325ef`: `22b3ec4` (03:56 UTC), `3c580ee` (04:00) and `1d59c72`
(04:03).

**Finding (RUS312, item 5): the cause is confirmed, the trigger isn't.**
Each merge's second parent is the one before it: `22b3ec4` merges the
agent's head `798eb0b`, `3c580ee` merges `22b3ec4`, `1d59c72` merges
`3c580ee`, and PR #462's timeline shows the queue committing all three
onto the branch. Main moved once, to `1d59c72`: one landing, built
three times, not three landings. So any retry after the branch push
(`Stop::Moved` and `LAND_ATTEMPTS`, a batch that ended, a recovered or
cut-off run) fetched the queue's merge back as the branch's head and
merged it again. q876 (`f2bcf6c`, then `851a260` 5 s later, PR #463) and
q12 (`944ad99`, then `368fdbc`) show the same pattern. What triggered
each retry needs the runner's `merge-history.jsonl`, which isn't
reachable; q876's 5-second gap rules out the ~30 s settle wait timing out
and a cut-off run as its trigger. Landing main only (2.5, done) makes
every trigger harmless: a retry merges the agent's head again, so it
can't nest. Test: `pull_requests::a_landing_tried_again_after_main_moved_merges_the_agents_head_once`
fails on the old code exactly as q874 did.

**Done (RUS318): the merge is built deterministically.** The queue's
merge commit is now a function of `(target tip, agent head, entry)`
alone (`integrate/stamp.rs`): `git merge`, the mechanical resolution of
generated files and the moved-roots fix only decide its tree; the
commit is then written with `commit-tree`, parents the target's tip (or
the batch chain so far) then the agent's head, the queue as committer,
the credited agent (or the queue) as author, both dates the later
parent's committer time, never signed, and the fixed message with its
`Aura-Queue-Entry` trailer. A run cut off anywhere now either finds its
head on main and records the merge that took it in (`landing_of`, not
main's tip, which may have moved on), or rebuilds the identical commit.
A branch tip the queue made is never merged again: it is unwrapped to
the agent's own head under it (`integrate/agent_head.rs`) and its PR
closed with a comment once that head landed. Tests:
`reproducible_landing::two_runs_of_one_landing_build_the_same_merge_commit`,
`::a_retry_after_a_cut_off_run_records_its_own_merge_on_main`,
`::a_push_whose_reply_was_lost_is_recorded_without_a_second_merge` and
`::a_queue_merge_on_the_branch_lands_the_agents_own_head_once`; the
first, second and fourth fail on the old code.

**Finding (RUS318): q883's two merges were an old runner build, not a
gap in item 5.** Main has `128974a` (04:56:18), the merge of main
`b68cd03` (q881) with the agent's head `797e48d`, then `5028ea3`
(04:59:32), the merge of the same `b68cd03` with `128974a`, with the
same tree: q874's nesting. PR #467's timeline shows the queue
committing both onto the branch, and GitHub took `5028ea3` as the PR's
head and merge commit. Only the branch push item 5 removed did that;
q881 had landed at 04:51:57, minutes before, while the runner upgrades
every 6 h (`UPGRADE_EVERY`), and neither merge carries the
`Aura-Queue-Entry` trailer q883 itself added. So the runner still ran a
build from before q881: a runner must run a build at or after q881
(`b68cd03`), and now this one, to be rid of it. The unwrap above makes
even such a tip harmless.

### 3.5 Only the lease holder has side effects (unlikely, medium cost)

**Failure.** Only the main push is fenced. Branch deletes, PR statuses,
comments and scan enqueues run on a runner that may have lost its lease
(the branch push went with item 5).

**Fix.** Check the held lease (not expired, by this process's clock,
with the skew as margin) before each side effect. A runner with a stale
lease can still never push main: the atomic push fails on the lease ref,
also when the lease was taken while the push was under way
(`tests/it/lease_push.rs`).

### 3.6 One source of truth for entry ids (certain today, low cost)

Covered by 2.2: ids from the runner only, seeded from main's history,
with a trailer in each landing commit.

### 3.7 Time limits on every wait (rare, low cost)

Every external call has one today (section 1). The app's 60-min inline
start still needs shortening, and goes with 3.2; the lease lock across
the push went with item 5. Add a time limit on the runner's whole poll
handler (30 s) so a slow page can't hold a route.

### 3.8 Direct pushes skip the queue (happens, decision)

GitHub Actions is off, so the queue is the only gate, and main's
first-parent history has commits pushed directly (`f963c43`, `643195e`,
and `7f7ee52` merged by hand). A GitHub ruleset on main that allows only
the queue's identity to push would close it. See Decisions.

## 4. Several runners at once, as a tree

### 4.1 Two roles

- **One coordinator** holds the lease, owns the queue state, plans the
  runs, and is the only one that pushes main or touches PRs.
- **Any number of testers** are stateless. Each gets a base commit, a
  list of branch heads and the check scope, builds the merge, runs the
  checks and returns per-crate results with the commit sha it tested.
  They never touch the lease, main or PRs.

Main still moves only to a fully tested commit, because only the
coordinator's fenced push moves it, and only to a sha a tester reported
passing. A tester's result is checked against the sha the coordinator
built (or rebuilt deterministically, 3.4), so a confused tester can
waste work but can't land anything.

### 4.2 How the testers are used, in order of payoff

**1. Test each prefix of a batch on its own tester.** `integrate/
batch.rs` already builds the chain `T → M1 → M2 → M3 → M4`. Test each
`Mi` on a separate tester at once, then land the longest prefix that
passed. If `M3` fails and `M2` passed, entry 3 is the culprit with no
bisection rounds. With `k` entries this costs `k` testers for one round
where today's bisection takes up to `log2 k` rounds. This reuses nearly
all of the batch code; `Planner` in `batch.rs` stays the fallback when
fewer testers are free.

**2. Test as a tree.** Leaves test each entry alone on `T`, in parallel,
which also gives each agent its own report early. Inner nodes test the
merge of their children; the root is the batch tip that lands. A failed
inner node with passing children is an interaction between the two
halves: rebuild that subtree with one side dropped. A failed leaf drops
its entry and the subtree above it is rebuilt without it.

```text
               M1234  (lands)
             /       \
          M12         M34
         /   \       /   \
       e1    e2    e3    e4     each tested alone on T
```

**3. Reuse check results by content: the Merkle part.** Git trees are
already Merkle trees, and a crate's folder hash changes exactly when its
contents change. Key each crate's check result by a hash of the
toolchain, `Cargo.lock`, and the tree hashes of the crate and every
workspace crate it depends on. A merge whose inputs for crate X match
what a leaf already tested reuses that result with no loss of the
guarantee, since X ran on identical inputs. This makes inner nodes
cheap.

Two caveats. [merge-queue-runner.md](merge-queue-runner.md) §1 found
that almost everything depends on the root crate, so a change there
invalidates every result. And a test that reads anything outside its
declared inputs (aura-db's live Postgres tests, a `build.rs` reading
environment variables, files outside the crate) must be marked
non-reusable. How much this saves depends on an audit of how hermetic
the tests are; `.aura/queue-check.sh` already has the per-project and
per-crate selection to build on.

### 4.3 Lease and fencing for N runners

- One lease per repo, as today. The coordinator is whoever holds it.
- Testers hold no lease. A work item is `(epoch, base, heads, scope)`;
  the coordinator ignores a result for an epoch that isn't its own.
- A standby runner watches the lease and takes it at expiry plus the
  skew (epoch + 1), which the protocol already supports. It reads the
  queue state from the shared store (4.4) and recovers runs as
  `Processor::recover` does.

### 4.4 Where the queue state lives

With more than one machine, queue state can't live on one disk. The
`merge_queues` and `merge_history` tables that `aura-store-shadow`
already copies to Postgres become the source of truth, with the row lock
`docs/postgres-migration.md` already plans (`SELECT ... FOR UPDATE` on
`merge_queues`, with a lease). Queue state stays out of git refs: the
design deliberately keeps it out of public repos, and only the lease
lives on the remote.

### 4.5 Cost in machines

At the boxd rates in [merge-queue-runner.md](merge-queue-runner.md) §8,
an `S8x32` tester costs about €0.45 to €0.55 per hour while testing and
about €0.003 to €0.005 per hour hibernated. Testers are made on demand
and hibernate when idle, so N testers cost about N times as much only
while a burst runs: a burst of 8 entries tested as prefixes on 4 testers
costs about the same machine-hours as today's bisection, in a quarter of
the wall time. The coordinator can be small (it builds merges, runs no
checks) once testers exist. Each tester needs a warm cache to be fast;
a tester made from a snapshot of the coordinator's cache starts warm.

### 4.6 Phased path

| Phase | What | Shippable alone |
|---|---|---|
| 1 | Ingest from GitHub; key entries by `(branch, head)` (2.1, 2.2) | yes; 2.1 and the id half of 2.2 done |
| 2 | App read-only; delete the sync code (2.3, 2.4) | yes |
| 3 | Queue as its own service with the watchdog on the machine (3.1, 3.2) | yes |
| 4 | Queue state in Postgres; standby takeover (4.3, 4.4) | yes |
| 5 | Coordinator and testers; batch prefixes in parallel (4.2.1) | yes |
| 6 | Per-crate result cache; tree merges (4.2.2, 4.2.3) | yes, after the hermeticity audit |

## 5. First five work items

Each is small enough for one member and one queue entry.

1. **Done (q877).** **The runner picks up `aura/*` branches itself.** In
   `runner/scan.rs` and `scan.rs`, list branch heads with one
   `ls-remote` per poll and queue unseen heads with the scan's rules.
   Test: a push the app never forwarded is queued and lands.
2. **Done (`aura/runner-only-entry-ids-rus315`).** **Ids from the
   runner only, and a trailer on each landing.** Seed
   `next_seq` from the highest `(qN)` on main's first-parent history;
   add `Aura-Queue-Entry:` to each merge commit the queue makes. Test: a
   runner on an empty disk never reuses an id main already has.
3. **Done (RUS313).** **Planned stops don't use up attempts** (3.3).
   Test: three clean restarts in a row leave the entry queued with
   attempts 0.
4. **Done: the runner saves its spec and starts at boot** (3.1, first
   half). The node keeps `RunnerSpec` in its data folder and starts the
   runner from it when it starts, without `POST /v1/queue/start`; on a
   runner machine the node is a systemd unit, so it starts at every
   boot. Test: a node restarted with a saved spec serves the queue
   routes and lands (`a_node_restarted_with_a_saved_spec_serves_the_queue_routes`).
   **Also done: the machine's watchdog** (3.1, second half). The node
   exits for systemd to restart it once a lease call has waited 6 min,
   and pings systemd's watchdog while none has. Tests: a stalled
   renewal restarts, a healthy one doesn't
   (`aura-node` `handlers/cloud/queue_watchdog/tests.rs`).
   **Reboot check on the real runner (RUS317, 2026-12-04): not done;
   the runner isn't on item 4's build.** The user rebuilt the app on
   main at `0cc721d3` (with `a1e413fe`), quit it and rebooted
   `aura-queue-8ca31cee`. Afterwards the node answered `/health` and the
   runner held the lease as `runner:aura-queue-8ca31cee`, epoch 11 (as
   since at least 04:45Z), renewing it every minute, and it landed q952
   15 s after its push with the app closed. But no landing on main
   carries the `Aura-Queue-Entry` trailer, which every landing has had
   since item 2 (q883, 04:56Z), and q952's merges are dated by the clock
   and nested three deep (one per retried landing), which item 3.4's
   deterministic merge (q888) ended. So the runner runs a build from
   before q883: before item 4 itself (q885), the watchdog (q894) and
   `a1e413fe`. It was never recycled onto the hub's build, so this boot
   tested nothing of item 4; whether the machine rebooted at all can't
   be told from outside (`/health` reports `git_sha: null` and no boot
   time; the runner's SSH and node routes need the hub's credentials).
   To do: put the runner on the current build (the app's supervisor
   recycles it onto each new hub build once no run is under way there,
   since `UPGRADE_EVERY` stopped holding back a new build), check its landings carry the trailer, then reboot it once while
   idle. **Done (RUS339): `/health` reports the node's build and boot
   time without a token**, so this check needs no access to the
   machine: `git_sha` (the commit the binary was built from), `build`
   (the digest the hub compares), `started_at`/`uptime_secs` (the node
   process) and `machine_booted_at` (the machine's boot). For the check:
   `git_sha` should be `git rev-parse --short=12 origin/main` (or a
   commit after q894), and after the reboot both `machine_booted_at`
   and `started_at` should be later than the reboot was asked, a
   minute or so apart; a `started_at` well after `machine_booted_at`
   is only a node restart. A `null` `git_sha` means a build from before
   this change, so the runner is behind too. How to read it:
   `merge-queue-runner.md` §3, "Reading a runner from outside"; the
   HOST tab's runner row shows the same build. A
   false alarm along the way, q886, was reverted by q889: a node systemd
   starts lacks boxd's `AURA_GH_*`, but it never fills a claim's GitHub
   placeholder itself; `aura node claim --stdin` does that in the hub's
   exec session.
   **Reboot check, second try (RUS349, 2026-12-04): the runner resumed
   on its own, but on an older build, so the boot start is still not
   shown from outside.** The user rebooted `aura-queue-8ca31cee` once
   with the app closed, on main `ffb803bc`. From 15:17Z the lease was
   `runner:aura-queue-8ca31cee` at epoch 11, the same epoch as at 04:45Z,
   and it moved every minute (at :23.4 s). Taking the lease under
   another owner always raises the epoch (`lease.rs` `next_epoch`), so no
   other queue, the hub included, held it in between. The runner landed
   q978 at 15:20:53Z, before anyone pressed anything. Its `/health` still
   has no `git_sha`, `started_at` or `machine_booted_at`, so its build is
   older than q964. Landings q963 to q977 carry the trailer and the
   deterministic merge date, so it is no older than q888, with item 4's
   boot start. Only the app's supervisor upgrades the runner, and the app
   was closed. Proving the boot start still needs the runner on q964 or
   later and one more idle reboot.
   **"tested_on: this computer" was a label, not a local landing.** The
   hub's mirror marked a runner's entry `tested_by` only while it ran
   and cleared the mark when the entry finished, and `tested_on` reads a
   started entry without the mark as this computer. So every finished
   runner entry (q969 to q977, then q979 and q980, which COO2 watched
   start "on aura-queue-8ca31cee") read as this computer. Fixed in
   `aura/runner-landings-keep-tested-by-rus349`: a run there keeps the
   mark once it ends, and a run started here or queued again clears it.
   **q979 and q980 were not two runners.** q979's fenced push came back
   `[remote rejected] (failed)` on the lease. The push is atomic, so main
   didn't move. The lease stayed epoch 11. Only a queue holding the
   lease as `runner:aura-queue-8ca31cee` makes such a push, and one node
   hosts one runner (`queue_start_handler`). Sampled from 15:30Z, the
   lease moved once a minute plus once per claim between a run's steps,
   one writer's pattern. GitHub refused the ref without saying why, and
   `fenced_outcome` didn't know the bare `(failed)` (it looked for
   `[rejected]`), so the entry failed outright. q980 then failed with
   "could not read main on the remote": the `ls-remote` after its checks
   failed once, and `target_unchanged` failed the entry and threw its
   passed checks away. Both were one GitHub call failing once. Fixed in
   the same branch: a bare `[remote rejected]` on the fenced push is
   `Fenced::Moved` (retried from the fetch, still fenced on the same
   lease), and an unreadable tip goes on to the push, which never forces
   main and so is the check that counts. Tests:
   `a_landing_the_remote_refused_without_a_reason_lands_on_the_retry`,
   `a_target_github_did_not_list_after_the_checks_still_lands`,
   `a_ref_the_remote_refused_without_a_reason_is_tried_again`.
   **Reboot check, third try (RUS362, 2026-12-04): the runner is now on
   a build with item 4 and q964 and lands on its own, but the boot
   start is still not proven, because its machine hasn't booted since
   2026-12-03.** The app's supervisor moved the runner onto the hub's
   build. From 15:49:37Z its `/health` reports `git_sha` `ffb803bc8c8b`
   (q977, which includes q885's boot start, q894's watchdog and q964)
   and `build` `dc51732a658a9028`. Sampled from 15:41Z to 16:17Z, the
   lease stayed
   `runner:aura-queue-8ca31cee` at epoch 11, through the switch and
   after it, renewed about once a minute, so no other queue held it. On
   the new build the runner landed q986, then q988
   (`aura/runner-landings-keep-tested-by-rus349`, PR #507), q989
   (`aura/verify-the-queue-runner-came-back-after-rus349`, PR #499; on
   the old build at 15:27Z it had failed on a bare `fenced push`
   refusal) and q990, from about 16:00Z to 16:16Z. Each merge carries
   the `Aura-Queue-Entry` trailer. The runner's build (q977) predates
   q988, so it doesn't have the bare-refusal retry yet; the next
   upgrade brings it. But `machine_booted_at` is
   `2026-12-03T02:17:22Z`, which is before RUS317's reboot (on
   2026-12-04), RUS349's (15:17Z) and this upgrade. None of the three
   booted the kernel. A recycle hibernates and wakes the machine
   (`CloudHub::recycle_queue_runner`). The wake restores its memory and
   keeps `btime`, then the hub starts the node. So a wake reads as a
   node restart, not a boot, and the earlier "reboots" were most likely
   wakes too. The app has no reboot of its own: `MachineProvider`
   offers hibernate, wake and standby, but no reboot.
   To do, which only the user can do: with the queue idle (no entry
   under test in the QUEUE tab), quit the app, note the time and boot
   the machine `aura-queue-8ca31cee` from boxd, either a reboot or a
   stop and then a start, not a hibernate. Then three things show the
   boot start: `machine_booted_at` and `started_at` both after that
   time and about a minute apart, the lease still
   `runner:aura-queue-8ca31cee` at epoch 11, and the next push landing
   with the trailer while the app is still closed.
5. **Done (RUS312): the lease's lock isn't held across the push, and
   the queue lands main only** (2.5). Tests: a renewal while a push
   waits on the remote returns within a second
   (`lease_push::a_renewal_never_waits_for_a_landing_push`); a runner
   whose lease is taken while its push is under way gets `NotOwner` and
   main doesn't move
   (`lease_push::a_queue_whose_lease_was_taken_during_its_push_moves_nothing`);
   a landing retried after main moved merges the agent's head once
   (q874, 3.4).

After these, phase 2 (the app read-only) is the large deletion.

## 6. Decisions

Each is the conventional, safe option; the user can change any of them.

- **Last resort for a repo with a runner:** a fresh runner machine or a
  standby taking the lease, not landing on the user's computer. Local
  landing stays only as a mode for repos without GitHub or a boxd key,
  or with the runner turned off explicitly. Why: it deletes the
  hand-back, gate and mirror code, and the laptop is the least available
  machine in the system.
- **The fence stays the lease on GitHub.** Why: it is the one check that
  holds whatever any process believes; Postgres adds a coordinator lock,
  never a second fence on main.
- **One coordinator with stateless testers,** not equal runners
  competing for the lease. Why: one writer keeps the queue's ordering
  and "no entry lands twice" simple to reason about.
- **Entries are keyed by `(branch, head)`; the runner gives display
  numbers.** Why: the content is what every match already uses.
- **Queue state goes to Postgres, not git refs.** Why: it stays out of
  public repos, and the tables already exist.
- **The per-crate result cache is opt-in per project** and waits for the
  hermeticity audit. Why: a wrong reuse would land an untested commit.
- **Direct pushes to main:** recommended, a GitHub ruleset allowing only
  the queue's identity to push main. Left to the user, since it also
  blocks pushes by hand.
- **The runner's node is a systemd service** (item 4), not a restart
  loop in a start script. Why: boxd machines run systemd, and it already
  restarts boxd's own daemon. A machine without it keeps the background
  start, which the hub starts again when it doesn't answer.
- **`Restart=on-failure`, not `always`.** A crash, an abort or a
  `SIGKILL` restarts the node; a clean `SIGTERM` doesn't. Why: an older
  hub stops the node with `pkill` and then starts it itself, and a
  restart by systemd in between would race that start. The hub's own
  stop and start go through `systemctl` when the unit is there.
- **The spec is kept in the node's data folder** (`merge-queue-runner.json`),
  not next to the queue file. Why: the queue file's folder is in the
  spec, so the node couldn't find it without the spec; the data folder
  is on the same persistent disk.
- **A release drops the kept spec.** Why: a runner that handed its queue
  over gave the lease up on purpose and must not take it back at its
  next boot.
- **The unit is enabled, not started, when installed.** Why: a node
  running already may be landing; it moves under systemd at its next
  start (the resize's reboot for a new runner, a wake, or the hub's
  restart of the node).
- **The node, not the unit, turns systemd's watchdog on** (3.1, second
  half): the unit has `NotifyAccess=main` and no `WatchdogSec=`; the
  node sends `WATCHDOG_USEC` when its watchdog starts. Why: the hub
  installs the unit on every runner start, while the node is upgraded
  separately, and a `WatchdogSec=` would kill an older node that never
  pings.
- **The stall restarts the node, not the runner in place.** Why: a
  renewal stuck that long may mean a wedged runtime or a leaked lock the
  in-place restart (`/v1/queue/restart`) would keep; a fresh process
  starts clean, and the kept spec brings the runner back within about
  a minute.
- **6 minutes, not the lease's 10.** Why: past git's own 5 min timeout,
  so a slow renewal git would end isn't cut short, and early enough that
  the restarted runner renews the lease before it expires; RUS308's
  10 min cut-off stays for nodes without systemd.
- **The clean stop marker is the saved put-back itself** (3.3), not a
  file of its own. Why: a stop that couldn't save it is treated as a
  crash, which is the safe side.
- **Recycles for trouble still count** (3.3). The supervisor hibernates
  a runner that went silent, let its lease lapse, or whose run hasn't
  moved for 3 h, and the machine watchdog restarts a node whose lease
  call waited 6 min; the run either cuts off may be the cause, and
  charging it keeps a bad entry from looping. The upgrade recycle waits for a drain,
  so it cuts nothing off.
- **Git work under way at a stop gets 20 s** (3.3): a merge or a
  landing, not the checks. It fits the runner's 30 s stop wait and the
  30 s systemd gives `aura-node.service` between SIGTERM and its kill.
  The app gives its own runs only its 5 s quit grace; one still in git
  work then is charged as before (local landing only).
- **Resuming partway through a step stays with 3.4.** A planned stop
  restarts the run from the merge, except git work under way, which
  finishes; the "already on the target" check covers a landing cut off
  anyway.
- **Stale git locks are cleared at recovery** (3.3): when a processor
  starts, and after a stall cut-off, before the entry it cut off runs
  again. Only while no git process works in the repo: none named `git*`,
  not a zombie, with its folder in the repo's top, git dir or the
  queue's work folder, read from `/proc`, so git orphaned by a crashed
  parent counts too. It waits up to 20 s for them; past that it leaves
  every lock, as before. Only a lock that is still the file listed before
  that check (same inode and modification time) is removed, so a git
  that started meanwhile keeps its own.
- **What the cleanup may remove depends on who owns the clone.** The
  runner owns its clone: every git lock in it (top-level files such as
  `index.lock`, `refs/`, `logs/`, `worktrees/`, `objects/info` and
  `objects/pack`). The app's local queue runs in the user's own repo, so
  only the queue's own: `refs/aura-queue/*` and its worktree's. Neither
  ever touches `<git dir>/aura/`, whose files are the queue's held
  locks, and neither follows a symlink.
- **Linux only.** The process check needs `/proc`; elsewhere (the app on
  macOS or Windows) nothing is removed, as before. The runner is Linux.

### Decisions made building items 1 and 2

- **Branch intake every 30 s, beside the 5-min PR scan.** One
  `ls-remote` is cheap, and a quiet poll reads nothing else: heads judged
  for good are remembered in memory (`BranchIntake`), and a restart only
  judges them once more. The PR scan stays for PRs from branches the
  intake skips, and for the hub when it lands.
- **What branch intake skips beyond the PR scan's rules:** a head the
  target holds already; a head committed more than 24 h ago (the queue's
  `queued_ttl`, after which a waiting entry expires anyway), so a fresh
  disk doesn't queue every old branch; and a branch whose open PR is a
  draft, until it is made ready. A stale branch is still queued by a new
  push, or by hand.
- **A push found on GitHub first takes the agent's origin** when the
  app's forward arrives, so its notices reach the agent.
- **The old `id` on the wire is ignored.** An older app still sends
  `EnqueueRequest.id`; serde drops it, so neither side needs upgrading
  first.
- **The hub takes the runner's ids.** The answer to a forward renames the
  hub's entry, so the agent hears the runner's number; an entry queued
  while the runner was away waits under a provisional hub id until the
  next mirror names it. A waiting hub entry holding a runner id moves to
  a new one. Only a running or finished hub entry from before this
  change can hold one; it keeps it, the mirrored entry keeps a hub id,
  and the clash is logged (`Imported::kept_ids`).
- **The seed reads main's whole first-parent history** at runner start
  (about 1,600 commits, milliseconds), from merge subjects and trailers,
  within 20 s; a failed seed is logged and the start goes on. A runner
  taking in a hand-back also counts past every id handed to it.
- **A fast-forward landing has no trailer:** it makes no commit. Only the
  local queue without a forge lands that way; the runner's PR landings
  are always merge commits. While the hub lands (fallback), it lands
  under its own ids, as before; 2.4 removes that path.

### Decisions made building 3.4

- **The merge's dates are the later parent's committer time, not the
  clock.** It is the newest moment the inputs name, so it never goes
  back before either side, and it is the same on every run. A merge
  therefore shows when its inputs were made, not when it landed; the
  landing time is in the queue's history and on GitHub.
- **No search for an existing tested merge.** Rebuilding gives the same
  commit id, so a cut-off run simply starts over and lands that commit;
  a merge already on main is found by the head being on main
  (`landing_of`), as before.
- **The message is always the canonical one.** A merge that conflicted
  in generated files used to keep git's conflict message and the queue
  as author; it now has the same subject, trailer and credited author
  as any other merge.
- **A branch tip the queue made is unwrapped, not restored.** The queue
  follows such a tip's second parents (at most 8) to the first commit it
  didn't make, lands that, and closes the PR with a comment; it never
  pushes to the branch to put the agent's head back (item 5's rule). In
  a batch such an entry leaves the chain and runs on its own.
- **A fast-forward landing stays a fast-forward** (local queue without a
  forge): it makes no commit, so there is nothing to rebuild.
