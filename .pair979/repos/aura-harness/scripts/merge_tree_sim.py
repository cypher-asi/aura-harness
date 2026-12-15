#!/usr/bin/env python3
"""Simulate the merge queue as built (one runner: adaptive batches and a
pipeline) against a two-level tree of runners: one leaf runner per area,
and a root runner that merges what the leaves passed and lands it on main.

Time is in checks: one full build-and-test of a batch takes 1.0. The queue
is busy (a backlog that never runs dry), so the numbers are its capacity.

Each entry is, independently:
- solo-bad with probability p: it fails its own check anywhere;
- cross-bad with probability q: it passes its own area's check but breaks
  when combined with another area's changes, which only the root (or a
  flat queue) sees;
- cross-conflicting with probability x: it merges with its own area but
  conflicts textually with another area's changes at the root, which
  sends it back to its leaf to merge main and be checked again.

A flat queue sees every failure as an ordinary check failure (p + q), and
a conflict cuts its chain before any check, so x costs only the tree.

The plan it informs: .aura/plans/merge-tree-of-runners_5e1d7a20.plan.md.

Usage: python3 scripts/merge_tree_sim.py [horizon in checks, default 1500]
"""

import heapq
import random
import statistics
import sys
from collections import deque
from dataclasses import dataclass, field


# A leaf stops taking entries while this many of its passed ones wait for
# the root, so a root that falls behind doesn't have leaves check work
# that main will have moved past.
BACKLOG = 16


@dataclass
class Entry:
    solo_bad: bool
    cross_bad: bool
    cross_conflict: bool
    picked: float = 0.0
    leaf: int = -1


@dataclass
class Stats:
    landed: int = 0
    failed: int = 0
    leaf_checks: float = 0.0
    root_checks: float = 0.0
    latencies: list = field(default_factory=list)


def first_bad(entries, bad):
    """The first bad entry's index by prefix bisection of a batch known to
    fail, and the probes it took."""
    flags = [bad(e) for e in entries]
    first = flags.index(True)
    lo, hi, probes = 0, len(entries) - 1, 0
    while lo < hi:
        mid = (lo + hi) // 2
        probes += 1
        if first <= mid:
            hi = mid
        else:
            lo = mid + 1
    return lo, probes


class Queue:
    """A runner's queue as built: adaptive batches of up to `batch`,
    `depth` segments checked side by side while nothing fails, bisection
    of a failing batch. `source(n, now)` gives up to `n` entries; `out`
    takes the passing ones."""

    def __init__(self, batch, depth, cost, bad, source, out, charge):
        self.batch, self.depth, self.cost = batch, depth, cost
        self.bad, self.source, self.out, self.charge = bad, source, out, charge
        self.size = batch
        self.front = deque()
        self.failed = 0

    def take(self, n, now):
        taken = []
        while self.front and len(taken) < n:
            taken.append(self.front.popleft())
        if len(taken) < n:
            taken += self.source(n - len(taken), now)
        return taken

    def give_back(self, entries):
        self.front.extendleft(reversed(entries))

    def step(self, now):
        """One round from `now`: when it ends, or None with nothing to do."""
        depth = self.depth if self.size == self.batch else 1
        segs = [s for s in (self.take(self.size, now) for _ in range(depth)) if s]
        if not segs:
            return None
        self.charge(len(segs) * self.cost)
        end = now + self.cost
        for i, seg in enumerate(segs):
            if not any(self.bad(e) for e in seg):
                self.out(seg, end)
                continue
            if len(segs) > 1:
                # Thrown away: checked on top of a failure. The failing
                # segment is narrowed down next, alone.
                self.give_back(seg + [e for s in segs[i + 1 :] for e in s])
                self.size = max(1, self.size // 2)
                return end
            j, probes = first_bad(seg, self.bad)
            self.charge(probes * self.cost)
            end += probes * self.cost
            if j:
                self.out(seg[:j], end)
            self.failed += 1
            self.give_back(seg[j + 1 :])
            self.size = max(1, self.size // 2)
            return end
        self.size = min(self.batch, self.size * 2)
        return end


def landing(stats):
    def land(entries, at):
        stats.landed += len(entries)
        stats.latencies += [at - e.picked for e in entries]
    return land


def run_flat(p, q, batch, depth, horizon, seed):
    rng = random.Random(seed)
    stats = Stats()

    def new(n, now):
        return [Entry(rng.random() < p, rng.random() < q, False, now) for _ in range(n)]

    def charge(c):
        stats.leaf_checks += c

    queue = Queue(batch, depth, 1.0, lambda e: e.solo_bad or e.cross_bad, new, landing(stats), charge)
    now = 0.0
    while now < horizon:
        now = queue.step(now)
    stats.failed = queue.failed
    return stats, now


def run_tree(p, q, x, leaves, root_batch, root_depth, root_cost, horizon, seed):
    """`leaves` queues (batch 4, no pipeline), one per area, feed a root
    queue of up to `root_batch` entries and `root_depth` segments whose
    checks cost `root_cost` (1.0 a full check; less when it reuses the
    leaves' results for crates only one of them changed)."""
    rng = random.Random(seed)
    stats = Stats()
    ready = [deque() for _ in range(leaves)]
    turn = [0]

    def new(k):
        def source(n, now):
            return [
                Entry(rng.random() < p, rng.random() < q, rng.random() < x, now, k)
                for _ in range(n)
            ]
        return source

    def to_ready(k):
        def out(entries, at):
            ready[k].extend((e, at) for e in entries)
        return out

    def charge_leaf(c):
        stats.leaf_checks += c

    def charge_root(c):
        stats.root_checks += c

    queues = [
        Queue(4, 1, 1.0, lambda e: e.solo_bad, new(k), to_ready(k), charge_leaf)
        for k in range(leaves)
    ]

    def root_source(n, now):
        # Round-robin over the leaves, so no area waits behind another.
        taken, idle = [], 0
        while len(taken) < n and idle < leaves:
            k = turn[0] % leaves
            turn[0] += 1
            if ready[k] and ready[k][0][1] <= now:
                e, _ = ready[k].popleft()
                if e.cross_conflict:
                    e.cross_conflict = False
                    queues[k].give_back([e])
                    continue
                taken.append(e)
                idle = 0
            else:
                idle += 1
        return taken

    root = Queue(
        root_batch, root_depth, root_cost,
        lambda e: e.cross_bad, root_source, landing(stats), charge_root,
    )
    events = [(0.0, k) for k in range(leaves)] + [(0.0, -1)]
    heapq.heapify(events)
    now = 0.0
    while events and now < horizon:
        now, k = heapq.heappop(events)
        queue = root if k < 0 else queues[k]
        full = k >= 0 and len(ready[k]) >= BACKLOG
        end = None if full else queue.step(now)
        heapq.heappush(events, (end if end is not None else now + 0.05, k))
    stats.failed = root.failed + sum(q.failed for q in queues)
    return stats, now


def run_tree_eject(p, q, x, leaves, groups, group_size, root_depth, root_cost, horizon, seed):
    """As `run_tree`, but the root takes whole groups (up to `group_size`
    of one leaf's ready entries), up to `groups` per batch and `root_depth`
    batches side by side. A failing batch is narrowed down to a group, not
    an entry: the groups before it land, and it goes back to its leaf,
    which merges main (now holding what it breaks with, so its own check
    fails) and narrows it down there, while the root goes on."""
    rng = random.Random(seed)
    stats = Stats()
    ready = [deque() for _ in range(leaves)]
    held = [False] * leaves
    turn = [0]

    def new(k):
        def source(n, now):
            return [
                Entry(rng.random() < p, rng.random() < q, rng.random() < x, now, k)
                for _ in range(n)
            ]
        return source

    def to_ready(k):
        def out(entries, at):
            ready[k].extend((e, at) for e in entries)
        return out

    def charge_leaf(c):
        stats.leaf_checks += c

    queues = [
        Queue(4, 1, 1.0, lambda e: e.solo_bad, new(k), to_ready(k), charge_leaf)
        for k in range(leaves)
    ]
    land = landing(stats)
    front = deque()
    size = [groups]
    failed = [0]

    def take_group(now):
        if front:
            return front.popleft()
        for _ in range(leaves):
            k = turn[0] % leaves
            turn[0] += 1
            if held[k] or not ready[k] or ready[k][0][1] > now:
                continue
            group = []
            while ready[k] and ready[k][0][1] <= now and len(group) < group_size:
                e, _ = ready[k].popleft()
                if e.cross_conflict:
                    e.cross_conflict = False
                    queues[k].give_back([e])
                    continue
                group.append(e)
            if group:
                held[k] = True
                return (k, group)
        return None

    def release(k):
        held[k] = False

    def root_step(now):
        depth = root_depth if size[0] == groups else 1
        batches = []
        for _ in range(depth):
            batch = []
            while len(batch) < size[0]:
                g = take_group(now)
                if g is None:
                    break
                batch.append(g)
            if batch:
                batches.append(batch)
        if not batches:
            return None
        stats.root_checks += len(batches) * root_cost
        end = now + root_cost
        for i, batch in enumerate(batches):
            bad = [any(e.cross_bad for e in g) for _, g in batch]
            if not any(bad):
                for k, g in batch:
                    land(g, end)
                    release(k)
                continue
            later = [g for b in batches[i + 1 :] for g in b]
            if len(batches) > 1:
                front.extendleft(reversed(batch + later))
                size[0] = max(1, size[0] // 2)
                return end
            j = bad.index(True)
            probes = max(0, (len(batch) - 1).bit_length())
            stats.root_checks += probes * root_cost
            end += probes * root_cost
            for k, g in batch[:j]:
                land(g, end)
                release(k)
            k, g = batch[j]
            for e in g:
                if e.cross_bad:
                    e.cross_bad, e.solo_bad = False, True
            failed[0] += 1
            queues[k].give_back(g)
            release(k)
            front.extendleft(reversed(batch[j + 1 :]))
            size[0] = max(1, size[0] // 2)
            return end
        size[0] = min(groups, size[0] * 2)
        return end

    events = [(0.0, k) for k in range(leaves)] + [(0.0, -1)]
    heapq.heapify(events)
    now = 0.0
    while events and now < horizon:
        now, k = heapq.heappop(events)
        if k < 0:
            end = root_step(now)
        else:
            end = None if len(ready[k]) >= BACKLOG else queues[k].step(now)
        heapq.heappush(events, (end if end is not None else now + 0.05, k))
    stats.failed = failed[0] + sum(q.failed for q in queues)
    return stats, now


def row(stats, span):
    lat = sorted(stats.latencies) or [0.0]
    checks = stats.leaf_checks + stats.root_checks
    return (
        stats.landed / span,
        checks / max(stats.landed, 1),
        stats.root_checks / span,
        statistics.median(lat),
        lat[int(len(lat) * 0.9)],
    )


SCENARIOS = [
    ("rare breaks across areas", 0.03, 0.005, 0.01),
    ("more breaks across areas", 0.03, 0.02, 0.03),
    ("many failures", 0.10, 0.02, 0.03),
]


def cell(stats, span):
    t, c, _, m, p90 = row(stats, span)
    return f"{t:.1f} ({c:.2f}; {m:.1f} / {p90:.1f})"


def main():
    horizon = float(sys.argv[1]) if len(sys.argv) > 1 else 1500.0
    seed = 7
    print("Each cell: landed per check-time (checks run per entry; check-times")
    print("from picked up to landed, median / p90).\n")
    for name, p, q, x in SCENARIOS:
        print(f"## {name}: p={p} q={q} x={x}\n")
        print("Flat, as built (batch 4):\n")
        print("| pipeline 1 | pipeline 4 | pipeline 8 |")
        print("|---|---|---|")
        print("| " + " | ".join(cell(*run_flat(p, q, 4, d, horizon, seed)) for d in (1, 4, 8)) + " |\n")
        print("The root's two ways of handling a failure, 16 leaves:\n")
        print("| root check costs | narrows to an entry | sends a group back |")
        print("|---|---|---|")
        for cost in (1.0, 0.3):
            a = cell(*run_tree(p, q, x, 16, 32, 4, cost, horizon, seed))
            b = cell(*run_tree_eject(p, q, x, 16, 8, 8, 4, cost, horizon, seed))
            print(f"| {cost} | {a} | {b} |")
        print("\nTree, root sends a group back, by leaves and root check cost:\n")
        print("| leaves | root check 1.0 | root check 0.6 | root check 0.3 |")
        print("|---|---|---|---|")
        for leaves in (4, 8, 16, 32, 64):
            cells = [
                cell(*run_tree_eject(p, q, x, leaves, 8, 8, 4, cost, horizon, seed))
                for cost in (1.0, 0.6, 0.3)
            ]
            print(f"| {leaves} | " + " | ".join(cells) + " |")
        print("\nOne runner's workers: a pipeline of W against W - 1 leaves and the root:\n")
        print("| workers | pipeline | tree |")
        print("|---|---|---|")
        for workers in (4, 8):
            flat = cell(*run_flat(p, q, 4, workers, horizon, seed))
            tree = cell(*run_tree_eject(p, q, x, workers - 1, 8, 8, 1, 1.0, horizon, seed))
            print(f"| {workers} | {flat} | {tree} |")
        print()


if __name__ == "__main__":
    main()
