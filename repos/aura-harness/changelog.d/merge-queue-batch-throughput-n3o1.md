### Narrowing down a failed merge-queue batch is faster

##### Fixed

- Narrowing down a failed batch no longer runs the failing tests on main
  again in every round. Once they passed on main's current commit, the
  later rounds on that commit blame the merge without checking main out
  and running them there, which saves several minutes a round. On
  2026-12-06 finding one failing merge took three rounds of 12 to 14
  minutes while the queue behind it waited.
