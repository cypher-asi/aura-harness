### The merge queue tests several entries together

##### Added

- The merge queue tests up to four waiting entries as one combined merge
  and lands them together, in order, at exactly the commit it tested; the
  target never points at an untested commit. A failing batch is narrowed
  down until its culprit fails on its own, so only that entry fails and
  its agent gets the same report as before; the others land. A conflict
  ends a batch before its tests run. Set `batch` in
  `.aura/merge-queue.toml` (at most 8; `1` lands one at a time). See
  `docs/merge-queue-runner.md`.
- Checks get the target commit their merge is onto as `AURA_QUEUE_BASE`;
  `scripts/queue-check.sh` uses it to pick the projects a whole batch
  changes.
