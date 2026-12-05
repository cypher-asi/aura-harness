### The app supervisor catches hangs, honours quits and shows its real state

##### Fixed

- A hang while the app shuts down is ended within its deadline: the
  supervisor now checks a beat the app writes, not only for the app to
  exit, and kills an app frozen for 5 minutes, a Restart or a watchdog
  exit that hangs, and starts it again.
- A quit the user asked for is never started again, even when it hangs
  or ends with a crash: past 40 s it is ended and stays ended, and the
  app kills its own quit past 30 s, so the database lock is let go.
- A new launch waits (at most 50 s) for an app still ending instead of
  failing on its lock, and ends an app whose supervisor died once it is
  past its time.
- Closing the terminal the app was started from ends neither the
  supervisor nor the app; Ctrl+C still quits both.
- The supervisor's panel says `Dead` when the supervisor has ended and
  `Stale` when it stops checking, instead of always `running`, and its
  RECENT reads across log rotations.

##### Added

- The supervisor's own journal, `logs/supervisor.jsonl`, and the records
  `app_unresponsive`, `app_quit_overdue`, `app_exit_hung`,
  `app_unkillable`, `app_taken_over`, `relaunch_waited`, `quit_overdue`,
  `supervisor_start` and `supervisor_end` (`docs/app-supervisor.md`).
