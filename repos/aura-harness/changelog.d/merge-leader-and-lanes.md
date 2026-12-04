### Merge leader and merge lanes

##### Added

- Merge lanes (`docs/merge-queue-runner.md` §7, Lanes): name lanes in
  `.aura/merge-lanes.toml` on the target, and the queue runner routes
  each push to the lane its files are under. Each lane's branch,
  `aura-lane/<name>`, has its own queue and lease, tested and landed as
  any queue; the lane's tip then lands on `main` as one entry. A lane
  whose tip breaks `main` is rebuilt on `main`, so only the push at fault
  fails. Without the file nothing changes.
- A `merge-runner` instance per lane in AGENTS (`MRU1`, ...), showing the
  lane's merge under test and its tip.
- Tree rounds record what each level did, and `queue_status` shows
  `run_stats.tree` with the root's break rate.

##### Changed

- The programmed agent that lands a repo's merges is now `merge-leader`
  (`MLE1`, was `merge-runner`, `MRU1`), and HOST's MERGE QUEUE RUNNER
  section is MERGE LEADER. Its machine, lease and behavior are the same.
