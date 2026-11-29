### A channel's coordinator sees the merge queue and the channel's tasks

##### Added

- Coordinators get two read-only tools. `queue_status` shows their
  channel's merge queue as its QUEUE tab does: each entry's PR, branch,
  owner, state, times, merge commit and failure reason, what is under
  test, a broken main and the recent landings, with `since`, `state` and
  `limit`. `channel_tasks` shows the channel's tasks as the to-do drawer
  does, and each member's factory stage and plan progress.
- When an entry lands, fails or parks, the coordinator gets a line for
  it once, gathered into one notice at most every 2 minutes, so its
  status stays current without asking.
