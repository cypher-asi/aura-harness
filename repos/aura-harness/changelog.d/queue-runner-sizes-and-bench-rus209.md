### Cloud machine sizes from boxd, and a queue runner benchmark

##### Added

- `aura cloud queue-bench` makes a fresh boxd machine of each size the
  org may use, times the merge queue's check there cold and then warm,
  destroys each machine, and writes the timings and costs to
  `~/.aura/queue-bench.md`, with the size to pick.

##### Changed

- Machine sizes are no longer capped at 8x32: the sizes an org may use
  are read from boxd at runtime (its quota ceiling and granted sizes),
  and `AURA_CLOUD_SIZE` / `AURA_QUEUE_RUNNER_SIZE` accept larger classes
  such as `16x64` and `32x128`.
- The merge queue runner defaults to the largest size the org allows and
  hibernates after 2 hours idle.
