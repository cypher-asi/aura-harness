#!/usr/bin/env python3
"""Measure, from main's history, the two numbers the merge tree plan
(.aura/plans/merge-tree-of-runners_5e1d7a20.plan.md) depends on, for the
merges the queue landed since a date:

- the root check cost: with check results reused by input hash, the share
  of a root batch's check that is in crates whose inputs two of its groups
  both changed (and so must be checked again);
- the cross-group conflict rate: how often an entry's change conflicts
  with the change of an entry in an earlier group of the same root batch,
  so the root sends it back to its leaf.

Merges are assigned to leaves in landing order, by shared crates with load
balancing (as the plan's assignment), and, for comparison, round-robin.
Each leaf's entries form groups of `--group` in order, and the root takes
`--groups` of them per batch, in the order they fill.

Selection follows `.aura/queue-check.sh`: a file is its deepest workspace
member's; the checked crates are the changed ones and every crate that
depends on them (normal, build and dev edges); a harness file every crate
builds with checks the whole workspace. aura-db and the gateway count as
one unit each. A crate's cost is its Rust source size, a stand-in until
check results record seconds (the plan's phase 3).

Conflicts are found with `git merge-tree` on the later entry's own branch
head. A head that already holds the earlier landing was written after it
(its agent merged main), so the pair can't conflict. Otherwise the two
were written side by side, as leaves would check them: they conflict when
the head merges with main just before the earlier landing and doesn't with
main just after it. A head that doesn't merge with main before it either
is counted as unknown. Conflicts only in files the queue settles itself
(changelogs, lockfiles) don't count.

Usage, from the monorepo's top:
    python3 repos/aura-harness/scripts/merge_tree_measure.py [--since 2026-12-01]
"""

import argparse
import json
import os
import statistics
import subprocess
from collections import defaultdict, deque

HARNESS = "repos/aura-harness"
DB = "repos/aura-db"
GATEWAY = "repos/aura-gateway"
ALL = "*"
EVERY_CRATE = ("Cargo.toml", "Cargo.lock", "rust-toolchain", "clippy.toml", "rustfmt.toml",
               "deny.toml", ".cargo/", "scripts/", "workspace-hack/", ".aura/merge-queue.toml")
NO_CRATE = ("docs/", "changelog.d/", ".aura/plans/", ".github/")
TOP_EVERY = (".aura/merge-queue.toml", ".aura/queue-check.sh", ".aura/queue-postgres.sh",
             "rust-toolchain")


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True, check=False)


def source_size(folder):
    total = 0
    for root, dirs, files in os.walk(folder):
        dirs[:] = [d for d in dirs if d not in ("target", "node_modules", ".git")]
        total += sum(os.path.getsize(os.path.join(root, f)) for f in files if f.endswith(".rs"))
    return total


def workspace():
    """Members (name -> folder from the top), each one's workspace
    dependencies over normal, build and dev edges, and costs."""
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=HARNESS, capture_output=True, text=True, check=True,
    ).stdout)
    top = os.path.abspath(".")
    folders, deps = {}, {}
    for package in meta["packages"]:
        if package["name"] == "workspace-hack":
            continue
        folder = os.path.relpath(os.path.dirname(package["manifest_path"]), top)
        folders[package["name"]] = folder
        deps[package["name"]] = {
            d["name"] for d in package["dependencies"] if d.get("path") and d["name"] != "workspace-hack"
        }
    deps = {name: {d if d in folders else "aura-db" for d in ds if d in folders or d == "aura-db"}
            for name, ds in deps.items()}
    deps["aura-db"], deps["aura-gateway"] = set(), set()
    def own_size(folder):
        if folder != HARNESS:
            return source_size(folder)
        # The root package's folder holds every member; only these are its.
        own = ("src", "tests", "benches", "examples")
        return sum(source_size(os.path.join(folder, d)) for d in own) + (
            os.path.getsize(os.path.join(folder, "build.rs"))
            if os.path.exists(os.path.join(folder, "build.rs")) else 0)

    cost = {name: max(own_size(folder), 1) for name, folder in folders.items()}
    cost["aura-db"] = max(source_size(DB), 1)
    cost["aura-gateway"] = max(source_size(GATEWAY), 1)
    closure = {}
    for name in deps:
        seen, todo = set(), [name]
        while todo:
            n = todo.pop()
            if n not in seen:
                seen.add(n)
                todo += deps.get(n, ())
        closure[name] = seen
    return folders, closure, cost


def unit_of(path, by_depth):
    """The unit a changed file belongs to, `ALL`, or None."""
    if path.startswith(DB + "/"):
        rest = path[len(DB) + 1:]
        return None if rest.startswith(("changelog.d/", "CHANGELOG.md")) else "aura-db"
    if path.startswith(GATEWAY + "/"):
        return "aura-gateway"
    if not path.startswith(HARNESS + "/"):
        return ALL if path.startswith(TOP_EVERY) else None
    rest = path[len(HARNESS) + 1:]
    if rest.startswith(EVERY_CRATE):
        return ALL
    if rest.startswith(NO_CRATE) or ("/" not in rest and rest.endswith(".md")):
        return None
    for name, folder in by_depth:
        if path.startswith(folder + "/"):
            return name
    return ALL


def landed(since):
    out = git("log", "origin/main", "--first-parent", f"--since={since}",
              "--format=%H %P %s").stdout.splitlines()
    merges = []
    for line in reversed(out):
        sha, *rest = line.split(" ")
        if "through the merge queue" not in line or len(rest) < 3:
            continue
        base, head = rest[0], rest[1]
        files = git("diff", "--name-only", base, sha).stdout.split()
        merges.append({"sha": sha, "base": base, "head": head, "files": files})
    return merges


def assign(entries, leaves, affinity):
    """The leaf of each entry, in order."""
    recent = [deque(maxlen=8) for _ in range(leaves)]
    window = deque(maxlen=leaves * 4)
    out = []
    for i, e in enumerate(entries):
        if not affinity:
            k = i % leaves
        else:
            load = [sum(1 for w in window if w == k) for k in range(leaves)]
            cap = 2 * (len(window) / leaves) + 1
            overlap = [
                0 if load[k] > cap or ALL in e["units"]
                else len(e["units"] & set().union(*recent[k]) if recent[k] else set())
                for k in range(leaves)
            ]
            best = max(overlap)
            pool = [k for k in range(leaves) if overlap[k] == best and load[k] <= cap] or list(range(leaves))
            k = min(pool, key=lambda k: load[k])
        recent[k].append(e["units"])
        window.append(k)
        out.append(k)
    return out


def batches(entries, leaves_of, group, groups):
    """Root batches: lists of groups, each a list of entry indices."""
    open_groups = defaultdict(list)
    filled = []
    for i, k in enumerate(leaves_of):
        open_groups[k].append(i)
        if len(open_groups[k]) == group:
            filled.append(open_groups.pop(k))
    filled += [g for g in open_groups.values() if g]
    filled.sort(key=lambda g: g[-1])
    return [filled[n:n + groups] for n in range(0, len(filled), groups)]


def root_cost(batch, entries, closure, cost):
    """Share of the batch's full selection checked again at the root."""
    changed = [set().union(*(entries[i]["units"] for i in g)) for g in batch]

    def touched_by(c, units):
        return ALL in units or bool(closure[c] & units)

    union = set().union(*changed)
    full = [c for c in closure if touched_by(c, union)]
    again = [c for c in full if sum(touched_by(c, u) for u in changed) >= 2]
    whole = sum(cost[c] for c in full)
    return (sum(cost[c] for c in again) / whole) if whole else None, whole


def settled_by_queue(path):
    name = path.rsplit("/", 1)[-1]
    return name == "CHANGELOG.md" or name.endswith(".lock") or "/changelog.d/" in f"/{path}"


def conflicts_with(commit, head):
    """Whether `head` merges with `commit` with a conflict the queue
    doesn't settle itself."""
    out = git("merge-tree", "--write-tree", "--name-only", "--no-messages", commit, head)
    if out.returncode == 0:
        return False
    files = [f for f in out.stdout.splitlines()[1:] if f.strip()]
    return any(not settled_by_queue(f) for f in files)


class Conflicts:
    def __init__(self, entries):
        self.entries, self.seen = entries, {}

    def between(self, i, j):
        """True, False, or None (unknown) for entries i landed before j."""
        if (i, j) in self.seen:
            return self.seen[(i, j)]
        a, b = self.entries[i], self.entries[j]
        if git("merge-base", "--is-ancestor", a["sha"], b["head"]).returncode == 0:
            result = False
        elif conflicts_with(a["base"], b["head"]):
            result = None
        else:
            result = conflicts_with(a["sha"], b["head"])
        self.seen[(i, j)] = result
        return result


def sent_back(batch, conflicts):
    """Entries of the batch that conflict with one of an earlier group,
    and the pairs that couldn't be told."""
    back, unknown = 0, 0
    for n, g in enumerate(batch):
        earlier = [i for h in batch[:n] for i in h]
        for j in g:
            found = False
            for i in earlier:
                c = conflicts.between(min(i, j), max(i, j))
                if c is None:
                    unknown += 1
                elif c:
                    found = True
            back += found
    return back, unknown


def main():
    args = argparse.ArgumentParser()
    args.add_argument("--since", default="2026-12-01")
    args.add_argument("--group", type=int, default=4)
    args.add_argument("--groups", type=int, default=8)
    args = args.parse_args()
    folders, closure, cost = workspace()
    by_depth = sorted(folders.items(), key=lambda kv: -len(kv[1]))
    entries = landed(args.since)
    for e in entries:
        e["units"] = {u for u in (unit_of(f, by_depth) for f in e["files"]) if u}
    code = [e for e in entries if e["units"]]
    every = sum(ALL in e["units"] for e in code)
    print(f"{len(entries)} queue merges since {args.since}; {len(code)} change code, "
          f"{every} of them something every crate builds with\n")
    conflicts = Conflicts(code)
    print(f"Groups of {args.group}, {args.groups} groups per root batch.\n")
    print("| leaves | assignment | root batches | root check cost, mean / median | "
          "sent back for a conflict | pairs not told |")
    print("|---|---|---|---|---|---|")
    for leaves in (4, 8, 16):
        for affinity in (True, False):
            of = assign(code, leaves, affinity)
            bs = [b for b in batches(code, of, args.group, args.groups) if len(b) > 1]
            costs = [(root_cost(b, code, closure, cost)) for b in bs]
            shares = [s for s, _ in costs if s is not None]
            weighted = sum(s * w for s, w in costs if s is not None) / max(sum(w for s, w in costs if s is not None), 1)
            back = unknown = total = 0
            for b in bs:
                n, u = sent_back(b, conflicts)
                back, unknown = back + n, unknown + u
                total += sum(len(g) for g in b[1:])
            label = "shared crates" if affinity else "round-robin"
            median = statistics.median(shares) if shares else 0
            print(f"| {leaves} | {label} | {len(bs)} | {weighted:.2f} / {median:.2f} | "
                  f"{back} of {total} ({back / max(total, 1):.0%}) | {unknown} |")
    told = [v for v in conflicts.seen.values() if v is not None]
    side_by_side = sum(1 for (i, j), v in conflicts.seen.items()
                       if git("merge-base", "--is-ancestor", code[i]["sha"], code[j]["head"]).returncode)
    print(f"\n{len(conflicts.seen)} pairs looked at; {side_by_side} written side by side "
          f"(the later head doesn't hold the earlier landing); {sum(told)} conflict.")
    print("\nWhere a root check's cost goes: each crate's share of all code, and how often a "
          "root batch checks it again (16 leaves, shared crates):\n")
    of = assign(code, 16, True)
    bs = [b for b in batches(code, of, args.group, args.groups) if len(b) > 1]
    again = defaultdict(int)
    for b in bs:
        changed = [set().union(*(code[i]["units"] for i in g)) for g in b]
        for c in closure:
            if sum(ALL in u or bool(closure[c] & u) for u in changed) >= 2:
                again[c] += 1
    whole = sum(cost.values())
    print("| crate | share of code | checked again in |")
    print("|---|---|---|")
    for c in sorted(cost, key=lambda c: -cost[c])[:10]:
        print(f"| {c} | {cost[c] / whole:.0%} | {again[c]} of {len(bs)} batches |")
    for size in (2, 4):
        shares = []
        for b in [b for b in batches(code, of, args.group, size) if len(b) > 1]:
            s, _ = root_cost(b, code, closure, cost)
            if s is not None:
                shares.append(s)
        print(f"\nWith {size} groups per root batch: root check cost mean "
              f"{statistics.mean(shares):.2f} over {len(shares)} batches.")


if __name__ == "__main__":
    main()
