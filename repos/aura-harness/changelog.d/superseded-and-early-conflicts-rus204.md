### The QUEUE tab drops fixed failures, and agents hear of conflicts sooner

##### Fixed

- A failed merge stayed FAILED on the QUEUE tab, with "Queue again",
  even after a later push of the same branch merged. Now it shows as
  SUPERSEDED, with a faint dot and no "Queue again". The coordinator
  sees it as `superseded`, and overlap warnings stop counting it.

##### Added

- The merge queue checks each queued push for conflicts with main when
  it is queued and again each time something merges, using a dry-run
  merge that touches nothing. If a push would conflict, its agent is
  told then, with the files, instead of only when the queue reaches it.
  The push stays queued; it's only a warning. Conflicts only in
  `CHANGELOG.md` or lockfiles don't count, because the queue resolves
  those itself.
