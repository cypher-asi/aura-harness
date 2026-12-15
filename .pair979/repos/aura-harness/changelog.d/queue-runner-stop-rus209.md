### The HOST tab shows the merge queue runner, and Stop

##### Added

- With the merge queue's cloud runner on, the HOST tab lists it under
  MERGE QUEUE RUNNER: its repository, machine, size, state (starting,
  landing, idle, hibernated, fallback, stopped), what an hour costs in
  that state and its estimated spend today.
- **stop queue runner** (`x` in the HOST tab, or `/cloud stop-runner`)
  stops it: the runner stops landing and releases its landing lease, the
  hub takes its queue back and lands from the next entry, and the
  machine hibernates. Nothing is lost or landed twice: a runner that
  can't be reached is stopped all the same, and the hub lands once its
  lease expires. Set `AURA_QUEUE_RUNNER=0` to keep it off after a
  restart.

##### Fixed

- `aura cloud queue-bench`'s pick no longer depends on runs that differ
  by under a second (a flaky test).
