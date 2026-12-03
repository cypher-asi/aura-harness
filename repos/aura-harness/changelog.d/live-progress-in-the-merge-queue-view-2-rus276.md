### Live progress in the QUEUE tab

##### Added

- The merge queue records the step each running entry is on (merging
  with main, building, running tests, aura-db's Postgres live tests,
  landing) and how long each step of a run took. A check can name a step
  with a `queue-check: stage: <key>` line; `.aura/queue-check.sh` marks
  the Postgres tests this way.
- The QUEUE tab shows the merge under test with its step, how long it
  has run and a progress bar with the time left, and each waiting merge
  with its place in line and a rough wait. Estimates come from the
  median of the 20 newest landings, per step. The tab updates on each
  step and redraws every few seconds while it shows progress. The detail
  view adds `Step`, `Progress` and `In line`.
- `queue_status` reports the step of the entry under test (`step`,
  `step_since`).

##### Fixed

- With the cloud runner on, the hub showed the entry the runner was
  testing as queued. It now shows it running, with its step, from each
  poll, without writing it to the hub's queue file.
