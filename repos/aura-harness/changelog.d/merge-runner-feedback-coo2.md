### The merge runner answers, offers to stop a merge for a move, and shows a cloud run's progress

##### Added

- The merge runner's row in MEMBERS has a menu: Open, Runner status, Run
  in the cloud, Run on this machine (the current one marked) and Stop.
  `/runner [status|cloud|local]` is in the slash menu.
- Moving a channel's merges to the cloud while one lands on this computer
  asks first: `y` stops it (it waits again, uncharged, for the cloud
  runner), any other key lets it finish and the move follows on its own,
  instead of refusing with "local run is finishing; retry after it
  drains". The channel's chat says what the move waits on as it does.

##### Changed

- The merge runner's row says how long the step under way has run of its
  usual time, and the tests finished of all (`batch of 4 · test 11 of ~12
  min · 340/900 tests`). A run with no heartbeat is no longer called stuck
  while its step is within half again its usual time, in the row, QUEUE,
  the stall notices and `queue_status` alike; past it, the row says the
  step is past its usual time.

##### Fixed

- `/runner` and the runner menu's answers show in the channel's chat
  (they went to the desktop tab of the session's active agent, often
  another one, and seemed to do nothing).
- A cloud runner recycled, replaced or moved to while merges kept the
  queue busy had its live feed followed on the old link: no lines, test
  counts or heartbeats reached the app, and every run read "no word from
  the run" until the queue went idle (#aura, 2026-12-11). The feed now
  follows the current link within 15 s, and a feed that can't be opened
  is logged as a warning.
