### Merges are tested and land on a cloud runner, one at a time

##### Changed

- The merge queue's cloud runner is on by default (`AURA_QUEUE_RUNNER=0`
  turns it off). For a repo on GitHub, once a boxd key is set, a boxd
  machine of its own builds, tests and lands the merges, and the hub
  starts it as soon as its cloud is up. This computer lands nothing
  while the runner is on: merges wait while it starts, can't start or
  can't be reached, and the HOST tab (`unreachable: merges wait`,
  `can't start: merges wait`) and the QUEUE tab, under the repo, say
  why. Stopping the runner (HOST tab, `/cloud stop-runner`) lands them
  here until the app restarts.
- The merge queue tests and lands one entry at a time by default, so
  each merge's own build and tests pass before it lands. `batch` in
  `.aura/merge-queue.toml` (up to 8) still tests several together.
- A runner machine that is made, or woken from sleep, gets the hub's
  aura build first, so it lands with the merge queue the hub runs.
