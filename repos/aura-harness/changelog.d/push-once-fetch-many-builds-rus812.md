### Cloud machines fetch one pushed build instead of an upload each

##### Added

- `AURA_BUILD_SOURCE` (`cloud` by default, or `local`), shown by
  `aura cloud status`. With `cloud`, a hub build the merge queue runner's
  cache lacks (a dirty tree, a branch, a commit not built yet) is pushed
  there once, and every new machine fetches that copy inside boxd's
  network; the boot fact `build source` says `runner cache (pushed)`.
  Before, each machine got its own 59 MiB upload from this computer,
  which timed out on a slow link. `local` keeps the per-machine upload.
- The runner's build cache takes in a pushed build on its first fetch,
  after checking its blake3 is its id and its sha256 the manifest's;
  `index.json` is version 2 (`origin: published | pushed`), and version 1
  still reads.
