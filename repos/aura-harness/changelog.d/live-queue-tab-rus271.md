### The QUEUE tab follows each merge live, with a bar for every merge in flight

##### Added

- The entry under test streams what it does as it happens: fetching and
  merging with main, what each project builds and tests, Postgres
  starting and aura-db's live tests, the crate being compiled, nextest's
  test count and each failing test, and the landing. The running entry's
  last row in the list shows its newest line, and its detail opens with
  a `LIVE` section: each step (merge, build, test, land) with its dot,
  how long it took and its lines under it.
- `IN FLIGHT`, pinned under the list, has a bar for every merge waiting
  or running: the time so far and, when recent runs allow an estimate,
  the time left (`longer than usual` once a step runs past its usual
  time); `812/2115 tests` during the test step; a waiting merge's place
  in line and when it should start.
- The cloud runner pushes its feed to the hub over `WS /v1/queue/live`
  while merges wait or run, and a step that begins wakes the hub's poll
  at once, so states change within a moment instead of up to 15 s later.
- Each finished entry keeps when each of its steps started and ended;
  the usual time of a step is the median of the newest 10 landings.
