### The runner's `/health` says which build it runs and when it booted

##### Added

- A node's `/health`, still without a token, says which build it runs
  and when it started: `git_sha` (the commit its binary was built from,
  stamped at build time rather than read from a variable nobody set),
  `build` (the executable's digest the hub compares, on cloud nodes),
  `started_at`, `uptime_secs` and `machine_booted_at`. Whether the merge
  queue runner is on main's build, and whether it restarted or its
  machine rebooted, can now be told from outside
  (`docs/merge-queue-runner.md` §3, "Reading a runner from outside").
- The HOST tab's MERGE QUEUE RUNNER row shows the runner's build:
  `build 0cc721d3a1e4`, or `build 0cc721d3a1e4, not this app's …` while
  it is behind the hub's. The app logs the runner's build and start
  each time it links to it.

##### Fixed

- `/health` always reported `git_sha: null` outside the container
  images: it read `AURA_HARNESS_GIT_SHA`, which only the images set.
  `scripts/build-cloud-binary.sh` now passes the commit into its
  container build too, which can't read the repository's `.git`.
