### A machine that moved off the hub's old seed ships its own files again

##### Fixed

- `git_commit`, `git_commit_push` and `git_ship` on a cloud machine
  seeded with the hub's old uncommitted work refused to ship once the
  agent had stashed that work and moved to a newer main. They counted
  main's versions of the seeded files as edits to them. Now only what
  the commit itself adds on top of `HEAD` counts:
  - a seeded file it leaves as `HEAD` has it is ignored;
  - one that history changed since the seed is the agent's;
  - one whose seeded change was taken out holds only the agent's edit.

  A file still carrying the hub's change, mixed with the agent's, is
  refused as before. Once the workspace no longer descends from the
  seed's base, or history has changed every seeded file, the seed
  (`refs/aura/base`) is retired.
