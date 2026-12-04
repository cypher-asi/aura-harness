---
name: Merge lanes as a tree
overview: "Split the merge queue into two programmed agents the app spawns: one merge leader per repo, which alone does the final merge onto main, and merge runners, one per persistent lane branch, which test and land changes on their lane. Each lane is the existing queue with a lane branch as its target; each level above takes its children's tips as entries. Staged: measure with the tree that's built, rename today's runner as the leader, build lanes on the leader's machine, give each runner its own machine, then add levels if the measurements call for them."
todos:
  - id: record-levels
    content: "Stage 1: record root and leaf outcomes separately in tree round records (runs/attribute.rs round, RunRecord)"
    status: completed
  - id: enable-tree
    content: "Stage 1: confirm runner build at or after q1025, size it for 5 checks, set leaves = 4, compare landings per hour and measured q with merge_tree_sim.py"
    status: pending
  - id: leader-agent
    content: "Stage 2: today's merge-runner becomes the merge-leader programmed agent (ProgrammedAgent::MergeLeader, reserved name, own prefix); machine, lease owner and behavior unchanged; AGENTS, MEMBERS, HOST and docs renamed"
    status: completed
  - id: runner-agent
    content: "Stage 2: a new merge-runner programmed agent, one instance per lane (MRU1..n), with no instances until a repo has lanes"
    status: completed
  - id: lease-per-target
    content: "Stage 3: RemoteLease takes its ref as a field; the leader keeps refs/aura-queue/lease for main, each runner holds refs/aura-queue/leases/<lane>"
    status: completed
  - id: lane-intake
    content: "Stage 3: a parent takes a child lane's tip as one entry; nothing lands on or from a lane through a PR"
    status: completed
  - id: eject-sync
    content: "Stage 3: a lane whose tip fails on its parent is rebuilt on the parent's tip and its entries tested again; an idle lane fully landed is fast-forwarded to its parent"
    status: completed
  - id: leader-intake
    content: "Stage 3: the leader alone takes in aura/* branches, gives out ids and assigns lanes from .aura/merge-lanes.toml; ids seeded from the lanes' histories too"
    status: completed
  - id: leader-page
    content: "Stage 3: the leader's page carries every lane's entries, each naming its lane, and their runs, so the hub keeps polling one node"
    status: completed
  - id: one-machine-host
    content: "Stage 3: the leader hosts the lanes' queues as separate instances, each with its own file, worktree, cache and refs; integration tests on a bare origin"
    status: completed
  - id: machine-per-runner
    content: "Stage 4: the app spawns one machine per runner (aura-lane-<tag>-<lane>, role lane-runner) with the supervision it uses for the leader, and gives the leader each runner's address and token in its spec"
    status: pending
  - id: more-levels
    content: "Stage 5: inner lanes gated on the leader busy above 80% and the measured q; then remove the round-based crate::tree"
    status: pending
  - id: docs
    content: Update programmed-agents.md, merge-queue-runner.md §7, merge-queue-roadmap.md §4 and the merge-tree-of-runners plan
    status: completed
isProject: false
---

# Merge lanes: a merge leader and merge runners

## Two roles, two agents

Both are programmed agents the app shows; neither shares a lease.

- **Merge leader** (`merge-leader`, `MLE1`, one per repo). Today's runner,
  on its machine `aura-queue-<tag>`, lease owner `runner:aura-queue-<tag>`,
  holding `refs/aura-queue/lease`. It alone takes pushes in, names them,
  gives each to a lane, and moves `main`, landing lanes' tips. Without
  lanes it lands every push itself, exactly as before.
- **Merge runner** (`merge-runner`, `MRU1..n`, one per lane). It owns
  `aura-lane/<name>` and its lease `refs/aura-queue/leases/<name>`, and
  tests and lands its lane's pushes with batches, pipelines and bisection.
  It never moves `main` or writes to a PR.

```mermaid
flowchart LR
  P[agent pushes] --> LD[merge leader: intake, ids, routing]
  LD --> R1["MRU1, aura-lane/ui"]
  LD --> R2["MRU2, aura-lane/exec"]
  R1 -->|tip| FL[leader's queue on main]
  R2 -->|tip| FL
  FL -->|one fenced push| M[main]
  FL -.->|tip failed: rebuild| R2
```

## What was built (stages 1 to 3)

- **Stage 1.** Tree round records count each level (`RunRecord.tally`), and
  `queue_status` sums them in `run_stats.tree` with `root_break_rate`.
- **Stage 2.** `ProgrammedAgent::MergeLeader` (`MLE`) is today's instance;
  `MergeRunner` (`MRU`) has one instance per lane the leader's queue names.
  AGENTS, MEMBERS and HOST (MERGE LEADER) follow.
- **Stage 3**, in `aura-exec-merge-queue` (`crate::lanes`,
  `docs/merge-queue-runner.md` §7, Lanes):
  - `RemoteLease::on_ref`, `lane_lease_ref`, and a forced fenced push
    (`push_fenced_over`) for rebuilds.
  - `.aura/merge-lanes.toml` (`lanes::topology`), routing (`lanes::assign`).
  - `LaneHost`: each lane a `MergeQueue` with its own file
    (`RepoPaths::for_lane`), work folder, cache and private refs
    (`GitIntegrator::with_ref_scope`), run beside the leader's queue.
  - The feed: tips onto parents, fast-forward of idle lanes, rebuilds.
  - The runner routes every push to a lane, its page carries every lane's
    entries and runs, `act` reaches the queue holding the entry.
  - Tests on a bare origin (`tests/it/lanes.rs`): a push landing through
    its lane onto `main` and an idle lane brought up; a lane whose tip
    breaks `main` rebuilt, its culprit failing alone and the rest landing.

### Where it differs from the first design

- **A tip, not a chain.** A parent takes a lane's tip as one entry (a newer
  tip takes its place) instead of a chain of the lane's first-parent
  merges: the queue's rule that a branch has one waiting entry stays, and
  one check covers the whole lane.
- **Rebuild, not eject.** A tip that fails on its parent sends the lane's
  entries not on the parent back to the lane's queue, and the lane is
  forced to the parent's tip. The lane's own bisection then finds the
  culprit, which fails with its own report. It costs re-checking the
  lane's backlog, bounded by `backlog`, and needs no replay of merges.
- **No sync merges.** A lane is only fast-forwarded to its parent, when all
  of it landed and nothing runs on it; a lane behind its parent with work
  of its own is merged with the parent by the parent's own check.
- **No `agent_head` exception needed.** Nothing lands on or from a lane
  through a PR (`forge_for`), so the unwrapping, which only the PR path
  does, never sees a lane's tip.
- **No PR scan with lanes.** The scan queues on the leader's own queue; the
  branch intake sees every agent's push, and routes it.

## Still to do

- **Stage 1, operational:** size the runner for 5 checks, set `leaves = 4`,
  and read `root_break_rate` against `scripts/merge_tree_sim.py`.
- **Stage 3 tests not written:** a restart mid-rebuild, and an older hub
  that sees only the leader's lease.
- **Stage 4:** a machine per runner, spawned and supervised by the app
  (`aura-engine-cloud` `queue_runner.rs`, `aura-app` `factory/runner/`):
  `RunnerSpec` gains a lane; the leader routes to and reads from each
  runner's node, and the feed, which reads tips from the remote, stays.
- **Stage 5:** inner lanes are in the file format already (`parent`);
  add them when the leader is busy above 80% and the measured `q` says a
  level pays. Then remove the round-based tree.

## Risks

- **Waiting longer:** each level adds about one check-time before landing.
- **Rebuilds cost checks:** a failed tip re-checks its lane's backlog.
- **The leader is the ceiling:** its final check covers every lane's tip.
- **One machine for now:** lanes on the leader's machine build at once only
  as far as it has cores; stage 4 is where lanes pay in wall time.
- **`main`'s history gets deeper:** lanes' merges sit under their tips.
