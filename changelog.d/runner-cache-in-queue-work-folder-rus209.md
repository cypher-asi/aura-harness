### The queue runner's build cache sits where queue-check.sh keeps it

##### Fixed

- The merge queue runner's build cache moved next to its worktree, in
  the repo's queue work folder. `scripts/queue-check.sh` honours a
  `CARGO_TARGET_DIR` only there and replaces any other, so the runner's
  cache would have been ignored.
