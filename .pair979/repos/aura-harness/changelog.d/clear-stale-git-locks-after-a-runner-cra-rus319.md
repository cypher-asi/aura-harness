### The merge queue clears git locks a crashed run left behind

##### Fixed

- A merge queue runner that crashed, was killed or was cut off in the
  middle of git work no longer fails the entry it retries with "cannot
  lock ref", or misses its landing lease. When its processor starts, and
  after a stall, it removes the stale git lock files in its clone, but
  only while no git process works there. The entry is charged only the
  crash's attempt and lands. The app's local queue clears only the
  queue's own refs and worktree, on Linux.
