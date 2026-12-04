### A pre-ship check that can't finish no longer blocks a ship, and newer queue settings no longer stop older queues

##### Changed

- `git_ship`'s pre-ship check blocks the push only when the check runs
  and fails. One that runs past its 30 minutes, or can't be started,
  lets the ship go on and says so in its answer, since the merge queue
  still checks the entry.
- The merge queue reads a `.aura/merge-queue.toml` key it doesn't know
  as a warning in its log and leaves it out. Before, it refused the
  whole file, which stopped every queue whose build was older than the
  key. A key that reads as a typo of a known one (`targte`) is still
  refused.
