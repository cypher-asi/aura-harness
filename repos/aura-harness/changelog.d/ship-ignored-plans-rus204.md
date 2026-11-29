### `git_ship` works when the repo ignores the plans folder

##### Fixed

- `git_commit`, `git_commit_push` and `git_ship` failed with "The
  following paths are ignored" in a clone that lists `.aura/plans/` in
  `.git/info/exclude`. They named that folder themselves to leave plans
  out, and git refuses to stage a path it ignores. They now stage
  everything without naming it and take plan files back out of the
  commit afterwards, so plans still never land in a commit.
- A merge queue test of a refused GitHub sign-in sometimes failed with
  "Text file busy": it ran a stand-in `gh` right after writing it, while
  a test on another thread was forking. It now waits until the stand-in
  can run.
