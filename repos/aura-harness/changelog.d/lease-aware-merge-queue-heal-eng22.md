### A stuck merge queue runner is replaced on its own

##### Fixed

- The merge queue no longer sits idle behind a cloud runner that answers
  but has stopped landing. On 2026-12-04 the runner hung inside q844's
  landing push at 01:28 UTC (main and the landing lease had moved), and
  q857 to q864 waited for more than 40 minutes: the app's self-heal kept
  starting its count over whenever a waiting entry was cancelled or
  replaced, and an old runner can't be restarted in place. The app now
  also watches the landing lease, which a working runner renews every
  poll. Once it has been dead for 3 minutes while merges wait, the app
  restarts the runner, and hands the queue back to this computer at once
  if the restart can't be made, or 5 minutes later if the lease is still
  dead. Entries that finish without running no longer reset the count.
  Landing stays fenced on the lease, so nothing lands twice.
