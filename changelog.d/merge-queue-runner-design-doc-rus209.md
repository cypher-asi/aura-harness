### Merge queue runner and batching: design

##### Added

- `docs/merge-queue-runner.md`: the design for an opt-in, always-on merge
  queue runner on a boxd machine (the hub as its client, a lease on the
  remote so only one owner lands), batching with bisection, the speed
  measured from today's merges, and the cost.
- `scripts/queue-speed.sh`: the time between the queue's landings and how
  long each entry waited, read from git alone.
