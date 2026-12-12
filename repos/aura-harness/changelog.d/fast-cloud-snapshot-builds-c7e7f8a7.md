### Cloud members start without waiting on a full precompile

##### Changed

- A start uses the project's last snapshot whenever it can still host
  the member (same base, its commit known, ready on boxd), whatever
  changed since: lockfiles, the build command, the projects under
  `repos/` or the toolchain. The next snapshot builds in the background,
  on the last one while the toolchain holds, on the base otherwise.
- A start no snapshot can host (a first build, a new base, a lost
  snapshot) waits only for a light snapshot, the project cloned and its
  crates fetched, while the full build follows in the background on it.
  A custom build command is still built in full.
- Builds on the last snapshot upload only the commits since it, or
  nothing, instead of the project's whole history.

##### Added

- `snapshot build progress` lines in aura.log while a build runs:
  workspace, crates compiled, elapsed time and time since cargo last
  printed, at least every minute.
- `docs/cloud-snapshot-builds.md`: the choices, the measured problem and
  an ignored live test that measures builds on real boxd.
