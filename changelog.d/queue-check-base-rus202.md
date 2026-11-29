### A batch of queue entries runs every project's checks it needs

##### Fixed

- When the merge queue sets `AURA_QUEUE_BASE` (the target a batch of
  entries was built on), `scripts/queue-check.sh` picks the projects to
  check from everything the batch changes, not only its last entry, so
  a batch can't skip the gateway's or the harness's checks. Without the
  variable it works as before.
