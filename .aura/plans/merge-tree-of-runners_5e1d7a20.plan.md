---
name: Merge tree of runners
overview: Land several times more entries per hour by checking them on several leaf runners at once, each passing group merged and checked once more by the root runner that alone lands on main. Measured on this repo (phase 0, done), reusing check results per crate saves the root almost nothing, since one change already selects about half the code; the tree's gain is the leaves filtering failures so the root can take large batches. So the two-level tree comes next, and finer-grained reuse after it, as the lever past the tree's ceiling.
created_at: 2026-12-04T17:30:00Z
author: cursor
model: claude-opus-5-5
todos:
- id: measure
  content: "Phase 0: measure the root check cost and cross-group conflicts from main's history (scripts/merge_tree_measure.py)"
  status: completed
- id: leaf-runner
  content: "Phase 2a: leaves check groups on top of main and never land; built as the runner's own check workers (crate::tree, `leaves` in the queue config)"
  status: completed
- id: assign
  content: "Phase 2b: assign entries to leaves by shared folders with load balancing, so overlapping entries meet in one leaf and a busy area gets several leaves (tree::assign)"
  status: completed
- id: root
  content: "Phase 2c: the root takes whole groups round-robin, merges and checks them, lands the passing prefix in one fenced push, and sends a failing or conflicting group back to its leaf (integrate/tree.rs)"
  status: completed
- id: enable
  content: "Phase 2f: once the runner runs a build with trees and entry places (`MergeEntry::place`, which SWARM's graph draws the leaves from), set `leaves = 4` in .aura/merge-queue.toml on a runner machine sized for 5 checks at once (16x64; `leaves = 2` on the 8x32), and compare landings per hour with the queue's history"
  status: pending
- id: ops
  content: "Phase 2g: leaves on machines of their own, started, slept and recycled by the hub's supervisor, each publishing its passed groups as refs; QUEUE tab shows leaves"
  status: pending
- id: every-crate-scripts
  content: "Phase 2e: queue-check.sh maps each harness script to what reads it instead of checking the whole workspace for any file in scripts/ (6 of 95 code merges since Dec 1 checked everything for the icon generator alone)"
  status: completed
- id: reuse
  content: "Phase 3: finer-grained reuse, per test binary keyed by what it links, and splitting the crates most selections reach (aura-ui-terminal, aura-app), measured with merge_tree_measure.py's re-check table"
  status: pending
- id: third-level
  content: "Phase 4 (only if measured root load stays above 80%): middle runners per cluster of areas doing the root's job for their leaves"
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
- **Results can be reused by input hash** (the merkle part, phase 3). A
  test's key is the hash of the git tree hashes of what it builds from,
  `Cargo.lock`, the toolchain, the check script and what the check runs
  against (postgres version). A test whose key passed before isn't run
  again. At the root, that leaves what two groups' changes both reach.
  Per crate, that is nearly everything in this repo (phase 0 results).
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
   check-time. Phase 0 found that per-crate reuse leaves this repo's
   root check at 0.9 to 1.0 (below), so those are the numbers to expect
   from the tree, and finer-grained reuse is what lifts them.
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
- **The crates on top are where reuse helps least**: when two groups'
  changes both reach them, the root rebuilds and tests them. Phase 0
  measured how much of a check that is (next section).

## Phase 0 results (done)

`python3 repos/aura-harness/scripts/merge_tree_measure.py --since
2026-12-01`, over main's 110 queue merges since then (95 change code).
It selects crates as `queue-check.sh` does, assigns merges to leaves in
landing order, forms root batches of groups of 4, and costs a crate by
its Rust source size (a stand-in for check seconds).

**Root check cost with per-crate reuse:**

| groups per root batch | 2 | 4 | 8 |
|---|---|---|---|
| as the queue selects | 0.62 | 0.89 | 1.00 |
| files every crate builds with counted as no crate | 0.64 | 0.86 | 0.89 |

- One merge's own selection is a median 47% of all code (mean 56%): most
  changes are in crates that `aura-ui-terminal` (20% of the code),
  `aura-app` (18%), `aura-desktop` and the root package depend on, and
  those are checked again with them. In every 8-group batch, every one
  of the ten largest crates was changed below by two groups or more.
- 16 of the 95 changed a file every crate builds with: the icon
  generator `scripts/gen_carbon_icons.mjs` (6), `Cargo.lock` (5),
  `.aura/queue-check.sh` (2), other harness scripts and manifests.
- So per-crate reuse would save the root little here: the tree's
  numbers are the simulation's "1.0 root check" column, 11 to 28 per
  check-time against 3 to 4 for the queue as built (3 to 8 times), and
  its gain comes from the leaves filtering failures, which lets the root
  take batches of 32 entries that rarely fail.

**Cross-group conflicts:** none of the 173 pairs of landed merges written
side by side conflict. That says little: landed heads are the ones that
merged (an entry that conflicted was fixed and shipped again), and today
few entries are in flight at once. The queue's own record is the better
guide: about 10% of entries conflict with main at about 5 in flight, and
more in flight means more. The tree's assignment by shared crates is
what keeps that inside a leaf.

## Phases

### Phase 2: two levels

**As built (a to c).** The tree runs on the runner's machine: each leaf
is one of its check workers, and the processor plans each round from
what every leaf holds (`aura-exec-merge-queue`, `crate::tree`;
`docs/merge-queue-runner.md` §7, "Trees"). It differs from the design
below in four ways:

- Leaves don't publish groups as refs: the root builds every chain
  itself, so nothing crosses machines yet. That is phase 2g, with the
  operations (d) below.
- The leaf count is `leaves` in `.aura/merge-queue.toml`, like
  `pipeline`: with leaves as the runner's own workers it is a property of
  how the queue checks. It must only be set once the runner has the
  change, as for `pipeline`.
- A failing group is narrowed down by halves on its leaf, each half a
  round; the entry it ends on runs on its own, with the full diagnosis.
- Entries' paths are the files the queue records for them; todo paths
  aren't used.

At the same number of workers the simulation gives the tree about 4×
the pipeline's landings (17.1 against 4.3 per check-time with 8 workers,
3% failing), so it pays before any leaf has a machine of its own.

The design, as planned:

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

- **Every-crate scripts** (e, done)
  - `queue-check.sh` checks the whole workspace for any file in the
    harness's `scripts/`. Map the scripts tests read (the cloud build
    script, the invariant check) to the crates whose tests read them, and
    the rest to none, with a test per mapping in `tests/it/queue_check`.
    This helps the queue as built too.

### Phase 3: finer-grained reuse

Per-crate keys are too coarse for a workspace where one change reaches
half the code. Two ways to make the root re-check less, each measured
with `merge_tree_measure.py`'s table of how often each crate is checked
again:

- Reuse per test binary, keyed by the hashes of the crates it links and
  its own sources, so a change below `aura-app` that its integration
  tests don't link doesn't re-run them. The key is from git tree hashes
  (`git rev-parse HEAD:<dir>`) of each linked crate, the `Cargo.lock`
  entries they resolve, the toolchain, the check script and the check's
  services (postgres version). Pass records only, never from a run that
  retried a test, kept in a ref per runner and read by all.
- Split the crates most selections reach (`aura-ui-terminal`,
  `aura-app`) so a change below reaches less of them.

### Phase 4: a middle level (only if needed)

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
  assignment. Phase 2e is worth having even if the rest of phase 2
  waits.
