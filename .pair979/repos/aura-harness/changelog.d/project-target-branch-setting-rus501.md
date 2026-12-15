### Master-only repos land on master; queues follow a changed target

##### Fixed

- A repo whose only branch is `master` no longer gets stuck. The target
  is detected from origin's default branch (`origin/HEAD`, else `main` or
  `master`) instead of always being `main`. The local git agent now
  syncs `master`, new member branches start from `origin/master`, and the
  merge queue lands there (docs/target-branch.md).
- A merge queue waiting on a target that doesn't exist now follows a
  changed target within one turn, with no restart. It drops its holds on
  the old target and keeps a pause made by hand.
