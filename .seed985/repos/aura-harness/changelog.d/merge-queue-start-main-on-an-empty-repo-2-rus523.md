### The merge queue starts main on an empty repo

##### Added

- A project whose GitHub repo is empty no longer needs its first push
  made by hand. The merge queue creates the target branch (`main`) from
  the first entry it lands, after that entry's own checks pass, when the
  remote has no branch but agents' `aura/...` ones. It pushes the tested
  head unforced, makes the target GitHub's default branch, and records
  `created main on origin` in the entry's detail and `created_target` in
  its run record. A remote with any other branch still holds, now saying
  why. See `docs/target-branch.md`, "A repo with no main yet".
- Members can start on an empty repo: local member worktrees, cloud
  machines, `git_start_task` and `git_ship` work before `main` exists. A
  repo with no commit at all starts every member at one fixed `Start`
  commit, the same on every machine, so their branches share a root.

##### Changed

- An agent branch that GitHub made a repo's default is never read as the
  queue's target.
- The channel's target note, the local git agent and the cloud snapshot
  note say the queue creates a missing `main` with its first landing.
