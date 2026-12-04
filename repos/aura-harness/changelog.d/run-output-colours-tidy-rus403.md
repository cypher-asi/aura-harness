### Merge run output reads in two tiers

##### Changed

- A merge run's output (the merge over the chat, the merge runner's
  panel and the feed under each step of `LIVE`) is no longer one flat
  gray. What matters reads in the panel's text color: the step, the
  crate being compiled, each test and its result, warnings and the
  check's command. Supporting detail reads as secondary terminal text:
  cargo's verbs, versions, paths, times, hashes, flags and the long
  `-p` lists. Errors, failed tests, panics and `did not land` stay red.
- Runner worktree paths are shortened to the path inside the repo, so
  most `Compiling` lines fit on one row, and a step's header no longer
  repeats its name (`▸ build · bash .aura/queue-check.sh build · 21:29:36`).
  Only the screen is tidied; the log is unchanged.

##### Added

- A `Copy` button on the `OUTPUT` heading of a merge over the chat
  copies the run's output exactly as it came, with full paths.
