### Merge queue trees: leaves check groups side by side, the root lands them

##### Added

- `leaves = L` in `.aura/merge-queue.toml` (default 1, up to 8) runs the
  merge queue as a two-level tree. Each leaf is one of the runner's check
  workers and checks its own groups of entries on main. The root merges
  up to 8 groups the leaves passed, checks them together, and lands them
  in one push. A group that fails at the root goes back to its leaf,
  which narrows it down while the other groups keep landing. In
  simulation, 7 leaves and the root land about 4 times as many entries
  per check as a pipeline of 8 on the same workers. See
  `docs/merge-queue-runner.md` §7, "Trees".
- New entries go to the leaf whose entries change the same folders, so
  overlapping changes meet in one leaf's chain instead of at the root.
- Waiting entries say where they are in the tree, for example "passed
  its leaf's check; waits for the root".
