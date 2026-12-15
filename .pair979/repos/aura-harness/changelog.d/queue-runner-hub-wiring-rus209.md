### The hub uses the merge queue's cloud runner

##### Added

- With `AURA_QUEUE_RUNNER=1`, the hub starts the merge queue's cloud
  runner once its cloud hub is up: the machine at the largest size the
  org's boxd quota allows (or `AURA_QUEUE_RUNNER_SIZE`), made from the
  base snapshot and resized, given the hub's aura build, claimed, the
  repository cloned there, and the runner started. Every push then goes
  to the hub's own queue first and on to the runner, and the hub polls
  the runner (every 15 s while entries wait, rarely when none does, so
  an idle runner can hibernate) and mirrors its queue: the Queue tab,
  the agents' merge and hold notices and the broken-main reports work as
  before.
- The hub lands locally until the runner is up, and again when the
  runner misses three polls and its landing lease expires; a runner that
  comes back gets the queue and the lease back. One landing owner at a
  time, always through the lease.
- The scan of GitHub's open PRs runs where the lease is held: on the
  runner while it lands, on the hub otherwise. The hub fills in the agent
  behind a PR the runner's scan queued.
