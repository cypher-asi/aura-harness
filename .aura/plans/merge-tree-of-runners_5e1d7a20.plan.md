---
name: Merge tree of runners
overview: Land many times more entries per hour by checking them on several leaf runners at once, each passing group merged and checked once more by the root runner that alone lands on main. Check results are reused by the input hash of each crate, so the root re-tests only what two groups both changed. Measure first, then build result reuse (it helps today's queue too), then the two-level tree; a third level only if the root saturates.
created_at: 2026-12-04T17:30:00Z
author: cursor
model: claude-opus-5-5
todos:
- id: measure
  content: "Phase 0: record per-crate check time and input hashes per entry, and how often a batch fails only in combination; compute the root check cost and the cross-area break rate from a few days of history"
  status: pending
- id: reuse
  content: "Phase 1: reuse passed check results by crate input hash (git tree hashes of the crate and its path dependencies, Cargo.lock, toolchain, check script) in queue-check.sh, shared by all runners of a repo"
  status: pending
- id: leaf-runner
  content: "Phase 2a: a leaf runner role: checks groups on top of main and publishes each passing group as a ref with its check record; never lands"
  status: pending
- id: assign
  content: "Phase 2b: assign entries to leaves by shared paths with load balancing, so overlapping entries meet in one leaf and a busy area gets several leaves"
  status: pending
- id: root
  content: "Phase 2c: the root takes whole groups round-robin, merges and checks them with reused results, lands the passing prefix in one fenced push, and sends a failing or conflicting group back to its leaf"
  status: pending
- id: ops
  content: "Phase 2d: leaf machines started, slept and recycled by the hub's supervisor; leaf count in the hub's runner settings, not the repo's queue config; QUEUE tab shows leaves"
  status: pending
- id: third-level
  content: "Phase 3 (only if measured root load stays above 80%): middle runners per cluster of areas doing the root's job for their leaves"
  status: pending
---

# Merge tree of runners

## Why

The queue as built lands on one runner. Batching and the pipeline let it
check several entries per check, but it tops out at about 3 to 4 entries
per check-time (one build and test of a batch) however many workers it
has: a failure anywhere throws away every segment checked after it, and
the failures are narrowed down one check after another. At about 5
minutes a check (the history's median entry run is 3.2 minutes, p90 6.7),
that is 40 to 50 entries an hour. The queue landed at most 28 in an hour
on 2026-12-04, with tens of agents. Hundreds of agents each shipping
about once an hour need hundreds of landings an hour; thousands need
thousands.

## Shape

```mermaid
flowchart LR
  A1[entries, area A] --> L1[leaf runner 1]
  A2[entries, area A] --> L2[leaf runner 2]
  B[entries, area B] --> L3[leaf runner 3]
  C[entries, area C] --> L4[leaf runner 4]
  L1 -- passing group --> R[root runner]
  L2 -- passing group --> R
  L3 -- passing group --> R
  L4 -- passing group --> R
  R -- one fenced push --> M[main]
  R -. failing or conflicting group .-> L3
```

- **Leaves** run the queue as built (batches, bisection, notices to the
  agent), on top of the latest main, but never land: each publishes its
  passing entries as a group, a merge chain on main under
  `refs/aura-queue/ready/<leaf>/<n>` with its check record.
- **The root** is today's runner, the only holder of the landing lease.
  It takes whole groups round-robin across leaves, chains them on main,
  checks the chain, and lands every passing group in one fenced push.
- **Results are reused by input hash** (the merkle part). A crate's key
  is the hash of the git tree hashes of its folder and of each path
  dependency's, `Cargo.lock`, the toolchain, the check script and what
  the check runs against (postgres version). A crate whose key passed
  before isn't checked again. At the root, that leaves the crates whose
  inputs two groups both changed, and their dependents.
- **A failure at the root is narrowed to a group, not an entry.** The
  groups before it land, and it goes back to its leaf, which merges the
  new main (now holding the change it breaks with, so its own check
  fails) and narrows it down there while the root goes on. A group whose
  merge conflicts at the root goes back the same way.
- **Backpressure**: a leaf stops taking entries while 16 of its passed
  ones wait for the root, so leaves don't check work main has moved past.

The invariant stays: nothing lands unless its exact inputs passed a
check. A reused result is one, since its key is those inputs.

## What the simulation says

`python3 repos/aura-harness/scripts/merge_tree_sim.py` (busy queue,
1,500 check-times, seed 7). Entries fail their own check with
probability `p`, break with another area's changes with `q` (only the
root or a flat queue sees it), and conflict with another area's with `x`.
Each cell: entries landed per check-time (checks run per entry; check-
times from picked up to landed, median / p90). A root check cost of 0.3
means reuse leaves 30% of a full check.

Cross-area breaks rare (`p` 0.03, `q` 0.005, `x` 0.01):

| | 1.0 root check | 0.6 | 0.3 |
|---|---|---|---|
| flat, pipeline 1 / 4 / 8 | 2.7 / 3.8 / 4.3 | | |
| tree, 8 leaves | 18.9 (0.42; 5.0 / 10) | 21.4 (0.42; 2.2 / 5.0) | 21.7 (0.39; 1.3 / 3.3) |
| tree, 16 leaves | 24.9 (0.43; 11 / 23) | 36.0 (0.41; 5.0 / 12) | 43.1 (0.39; 1.6 / 4.4) |
| tree, 32 leaves | 28.6 (0.44; 22 / 41) | 46.8 (0.41; 13 / 23) | 80.8 (0.39; 3.6 / 8.4) |
| tree, 64 leaves | 28.4 | 47.1 | 98.8 (0.39; 11 / 18) |

More cross-area breaks (`p` 0.03, `q` 0.02, `x` 0.03), the likelier case
today (below):

| | 1.0 root check | 0.6 | 0.3 |
|---|---|---|---|
| flat, pipeline 1 / 4 / 8 | 2.4 / 3.0 / 3.2 | | |
| tree, 8 leaves | 11.0 (0.54; 13 / 22) | 16.5 (0.50; 5.2 / 11) | 18.4 (0.48; 1.8 / 4.5) |
| tree, 16 leaves | 10.7 (0.57; 29 / 51) | 18.2 (0.52; 16 / 29) | 32.3 (0.49; 5.6 / 12) |
| tree, 32 leaves | 10.8 | 18.1 | 36.7 (0.49; 17 / 31) |

With 16 leaves and that mix, narrowing a root failure to an entry
instead of a group lands 6.3 (full check) or 21.2 (0.3) per check-time,
against 10.7 and 32.3.

What follows:

1. **A tree lands 5 to 20 times what the queue as built does**, for about
   the same checks per entry (0.4 to 0.6): more machines at once, not
   more machine time per entry.
2. **The root is the ceiling**, and its check cost sets it. Without
   reuse the tree stops gaining past 8 to 16 leaves, at 11 to 28 per
   check-time. Reuse is a prerequisite, not an extra.
3. **How often areas break each other sets the rest.** At `q` 0.5% the
   tree passes 80 per check-time (about 1,000 an hour); at 2% it stops at
   about 37 (about 440 an hour). Assigning entries so that overlapping
   ones meet in one leaf is what keeps `q` low.
4. Latency is 2 to 5 check-times (10 to 25 minutes) while the root keeps
   up, against 1 to 6 for the queue as built; past its ceiling the wait
   grows.

## What the repo's history says

From main's queue merges since 2026-12-01 (109) and the queue's history:

- **Work is concentrated.** 61% of merges touch the UI stack
  (`aura-ui*`, `aura-desktop`), 27% `aura-app`, 19% the cloud crates.
  58 of 109 touch one coarse area, and 51 of those are the UI. One leaf
  per area would make the UI leaf the bottleneck, so leaves are assigned
  by shared paths with load balancing, and the UI gets several. Two UI
  leaves break each other more often than unrelated areas, which is why
  the second table is the likelier one.
- **Conflicts, not test failures, are what fails today**: in the last
  day about 20 of 204 entries conflicted and about 3 failed a check. A tree doesn't
  remove conflicts; grouping entries that share paths moves them to the
  leaf, where they cost nothing but the entry, and the todo paths and
  pre-ship check already cut them at the source.
- **The UI crates are where reuse helps least**: when two groups both
  change them, the root rebuilds and tests them. Phase 0 measures how
  much of a check that is, which is the root check cost above.

## Phases

### Phase 0: measure (small, now)

- `queue-check.sh` records, per entry, the crates it checked with their
  input keys and seconds, in the queue's history.
- The queue records whether a failing batch's entries each passed alone
  (a combination failure).
- A script reads a few days of it: the share of check time in crates two
  recent entries both changed (the root check cost, for leaf groups of
  4 to 8), and the combination failure rate (an upper bound on `q`).
- Decide the leaf count from the simulation with those two numbers.

### Phase 1: reuse check results by input hash

Worth having on its own: bisection probes and pipeline segments re-test
crates whose inputs an earlier check of the same run already passed.

- The key per crate, from git tree hashes (`git rev-parse HEAD:<dir>`)
  of the crate and each transitive path dependency, the `Cargo.lock`
  blob, `rust-toolchain.toml`, the check script's blob, the test command
  and the check's services (postgres version).
- Pass records only, written after a check passed whole, never from a
  run that retried a test; kept in a ref of the repo the runners share
  (one ref per runner, so pushes don't contend), and read by all.
- `queue-check.sh` skips a crate's tests whose key passed and says so in
  its output; `AURA_QUEUE_REUSE=0` turns it off.
- Tests: a crate whose dependency changed is checked again; a changed
  `Cargo.lock` or toolchain checks everything; a failed run records
  nothing.

### Phase 2: two levels

- **Leaf runner role** (a)
  - The runner code as built, with landing off: after a passing batch it
    publishes the group ref and a record (entries, the main it was
    checked on, keys of what passed), and tells the agent "passed, waits
    for the root".
  - Groups are based on the latest main the leaf fetched; an older base
    is fine, since the root checks the combination.
- **Assignment** (b)
  - The root (lease holder) assigns each new entry to a leaf. Entries
    whose changed paths overlap an entry a leaf holds go to that leaf;
    others go to the least loaded leaf; a leaf with more than twice the
    mean load has its next entry go elsewhere even when paths overlap.
  - Todo paths, when the entry's agent named them, count as its paths.
- **Root** (c)
  - As built, with groups as the unit: adaptive batches of up to 8
    groups, the pipeline as built, one fenced push for the passing
    prefix.
  - A failing batch is narrowed down to a group (about 3 probes for 8,
    each a cheap check with reuse); the group goes back to its leaf,
    whose entries are checked again on the new main and reported there.
  - A conflict when merging a group sends it back the same way before
    any check.
  - A leaf that stops answering has its groups and entries taken back
    after the lease's time, like a runner's run today.
- **Operations** (d)
  - The hub's supervisor starts, sleeps and recycles leaf machines as it
    does the runner, upgrading them between batches.
  - The leaf count and machine size are hub runner settings, not keys in
    `.aura/merge-queue.toml`, so older hubs and runners don't refuse the
    repo's config.
  - The QUEUE tab shows each leaf's group and where each entry is: in a
    leaf, passed and waiting for the root, or on the root.
  - Leaves are smaller machines than the root, which keeps a warm build
    cache of main.

### Phase 3: a middle level (only if needed)

If the root stays above 80% busy with a measured `q` and root check cost
that the simulation says a third level fixes, add middle runners per
cluster of areas that do the root's job for their leaves and publish
groups of groups. Each level adds a check to the latency, so not before
the root is the measured bottleneck.

## Risks

- **Stale bases**: groups checked on an older main fail at the root more
  often when main moves fast. The simulation counts this in `q`; the
  measurement in phase 0 includes it.
- **Reuse wrong**: a test whose result depends on something outside its
  key (time, network, a flaky test) passes once and is reused. Keys
  include the services; flaky tests are what the queue's flake handling
  is for, and reuse never records a run that retried.
- **Machines**: 8 to 16 leaves cost 8 to 16 boxd machines while the
  queue is busy; idle ones sleep, as the runner does.
- **Complexity**: a second runner role, the group refs and the
  assignment. Phases 0 and 1 are worth having even if phase 2 waits.
