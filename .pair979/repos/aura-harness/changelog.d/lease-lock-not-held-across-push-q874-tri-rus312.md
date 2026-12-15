### Merge queue: a renewal never waits on a push, and only main is pushed

##### Fixed

- The merge queue's lease renewal no longer waits for a landing push.
  The fenced push used to hold the lease's lock until git answered
  GitHub, so a renewal due during a slow push waited with it: the root
  of the q824 and q844 hangs, which a watchdog only cut off after 10
  minutes. The push now lets go of the lock while git runs, and a
  renewal made meanwhile answers at once from the lease the queue holds.
  A queue whose lease is taken while its push is under way still moves
  nothing: GitHub refuses the whole atomic push, and the queue holds
  until it has the lease again.
- The queue no longer pushes its tested merge onto the PR's branch
  before landing; it pushes main only, and GitHub marks the PR merged
  because its head is now on main. With the branch push, a landing that
  was tried again (main moved, the run was cut off) merged the queue's
  own earlier merge: q874 landed as three nested merges of one branch
  (`22b3ec4`, `3c580ee`, `1d59c72`), and q876 and q12 as two. Each
  attempt now merges the agent's own head, and the ~30 second wait for
  GitHub to show the branch push is gone.
