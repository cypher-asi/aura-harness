### The merge queue keeps testing in batches when an entry is already on main

##### Fixed

- A waiting merge whose commit reached main outside the queue (main
  pushed by hand, its PR's branch deleted) no longer makes every batch
  it is in fall back to testing one merge at a time. It is recorded
  merged on its own in a moment, and the merges around it are still
  tested and landed together. On 2026-12-06 two such merges kept the
  queue to one landing per run for about 35 minutes while merges piled
  up.
- A batch with a member whose branch was deleted without landing is
  tested up to that member, instead of not being built at all.
- Narrowing down a failed batch no longer runs the failing tests on main
  again in every round: once they passed on main's current commit, the
  later rounds on that commit skip it, which saves several minutes a
  round.
