### The merge runner says whether a quiet run works, hangs or is gone

##### Added

- While a merge queue run is under way, its runner sends a heartbeat
  every 15 s. During a build or test check the heartbeat also says the
  exact command running now, whether the check's processes are alive,
  their CPU time, how long they have gone without moving, the crates
  compiled and tests finished, and the tests running now with how long
  each has run.
- `queue_status`'s `testing.live` gives each run's `state` (`talking`,
  `quiet`, `working`, `idle` or `dead`), its `state_said`,
  `heartbeat_at` and the heartbeat's `check`. The QUEUE tab's detail
  shows the command, the check's processes and its longest running
  tests.

##### Changed

- `stuck` follows the state, not output silence alone. A silent compile
  or test that still uses CPU reads `quiet 17 min, working` and is never
  stuck. A check that is alive but has sat still for 5 minutes reads
  `idle 6 min, likely hung`. A check whose processes are gone, or a
  runner whose heartbeat stopped, is dead and stuck at once. With no
  heartbeat, the run falls back to the 10-minute silence rule as before.
