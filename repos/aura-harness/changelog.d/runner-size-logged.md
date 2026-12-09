### The merge queue runner's size says why

##### Changed

- Starting a merge queue runner logs the size it takes, the org's boxd
  ceiling, and whether `AURA_QUEUE_RUNNER_SIZE` named it. When boxd can't
  say the org's ceiling, a warning says the runner is sized under the
  platform's (8x32) instead, where before it was silently that small.
