### Projects pick their merge target branch, and master-only repos work

##### Added

- Each project has a target branch: the branch its merge queue lands on,
  its agents ship to and the local git agent follows. Right-click the
  project and pick **Target branch…** to set it, or leave the line empty
  to detect it again. **Project info** shows the branch, where it came
  from, and a warning when origin has no such branch. The setting lives
  in the repo's git config as `aura.target` (docs/target-branch.md).

##### Fixed

- A repo whose only branch is `master` no longer gets stuck. The target
  is detected from origin's default branch (`origin/HEAD`, else `main` or
  `master`) instead of always being `main`. The local git agent now
  syncs `master`, new member branches start from `origin/master`, and the
  merge queue lands there.
- A merge queue waiting on a target that doesn't exist now follows a
  changed target within one turn, with no restart. It drops its holds on
  the old target and keeps a pause made by hand. The project setting
  wins over `.aura/merge-queue.toml`, so it can be set before that file
  lands.
