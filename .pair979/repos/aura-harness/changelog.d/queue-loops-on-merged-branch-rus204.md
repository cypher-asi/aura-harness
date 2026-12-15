### The merge queue stops re-queuing a branch that is already on main

##### Fixed

- A branch kept on origin after its commits landed on main was queued
  again every few seconds, and each entry failed at once with "gh pr
  create: ... No commits between main and <branch>", prompting its agent
  to fix it, which queued it again. The queue now checks whether a
  branch's head is on the target before any PR call: such an entry is
  marked merged ("landed already"), its open PR (if any) is closed and
  its branch deleted, and no PR is opened.
- The same branch and head is never queued twice, whatever happened to
  it: merged, failed or cancelled heads are duplicates. A new commit, or
  "Queue again" by hand, runs it again.
- A branch that failed twice or more in a row waits before its next run:
  1 minute, doubling with each failure more, at most 30 minutes. Its
  pushes are kept, and other branches go first.
