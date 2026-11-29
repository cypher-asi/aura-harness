### A cloud agent can see why its commit tools are on or off

##### Added

- Every cloud turn's prompt now carries a `<commit_tools>` note with the
  hub's decision: the node's reported build, the hub's build, whether
  the node offers `git_ship`, on or off, and why. A stuck agent can
  quote it, since only the user can read the hub's log.
