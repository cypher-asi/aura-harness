### The app wakes back up from crashes, freezes and stuck queues

##### Added

- The desktop app runs under a small supervisor process that starts it
  again after a crash, the out-of-memory killer or a freeze, pausing
  2 seconds and doubling up to 32 before each restart. It gives up after
  5 crashes in 10 minutes or an app that fails as it starts, and closing
  the window, Ctrl+C or a stop ends both. `AURA_SUPERVISE=0` turns it
  off.
- A freeze of 5 minutes or more ends a supervised app, so that it is
  started again; saved work picks up where it was.
- A merge queue whose cloud runner lands nothing for 5 minutes while
  merges wait gets its runner started again. Still stuck 10 minutes
  later, the queue is handed back to this computer, and the runner is
  tried again an hour after that.
- Turns and starts that keep failing keep being retried every 30
  minutes, 12 more times, after their quick retries, and sign-in and
  plan-limit pauses that nothing would end are tried again from time
  to time, one agent at a time.
- The swarm journal records each of these: `app_restart`,
  `app_gave_up`, `stall_restart` and `queue_runner_heal`.
