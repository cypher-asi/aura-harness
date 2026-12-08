### The merge queue says why nothing runs

##### Added

- An entry next in line while nothing runs says why it doesn't start, on
  QUEUE and in `queue_status`'s `waiting_for`: no runner alive (`no runner
  is alive: aura-queue-8ca3 is unreachable: merges wait, last answered at
  10:12 UTC`), a runner that answers but starts nothing, the landing lease
  held elsewhere, a refused GitHub login, a drain, a failed step, a
  processor that stopped looking for work, or one that looked and found
  nothing to start. A fresh look that is about to start it still says
  `next in line`.
- The processor notes each look for work (`ClaimNote`), and the cloud
  runner sends its note on its page, so the hub shows the runner's.
  `queue_status` adds `runner` (machine, state, alive, last heard, last
  error, trouble) and `processor` (what it found, why that blocks, when it
  looked and since when).
- The land step says what it waits on, as the run's status and on every
  heartbeat: the GitHub check by name, a read of the target, the PR, the
  landing push, the branch's deletion. A quiet land step reads `quiet 12
  min, waiting 11 min on GitHub check cargo test on PR #889` instead of
  turning stuck, and `queue_status` gives `waiting_on` with its minutes.
- One GitHub check pending past 20 minutes fails the entry naming it
  (`GitHub check cargo test on PR #889 was still pending after 20 min`),
  instead of the land step sitting silent until the 30-minute cut-off.
  A pending job is named rather than its check suite.
- The channel's chat gets a line, once, when an entry has been next in
  line for 5 minutes with no run, or a run's step has been quiet for 5
  minutes, with why.
