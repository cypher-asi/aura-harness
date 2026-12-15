### Checks and agents' commands don't see the desktop supervisor

##### Fixed

- The merge queue's checks, the pre-ship check and every command an
  agent runs (over pipes or in a terminal) start without the desktop
  supervisor's variables (`AURA_SUPERVISED` and every
  `AURA_SUPERVISOR_*`). A test that reads them passed in CI but failed
  when the queue or an agent ran it from a supervised app.
