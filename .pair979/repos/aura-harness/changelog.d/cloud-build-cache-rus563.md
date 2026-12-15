### New cloud machines fetch the app's build from the merge queue runner

##### Added

- After each landing, the merge queue runner builds that commit's aura
  cloud build at low priority and keeps it on its own disk, keyed by
  build id (`aura_engine_cloud::build_cache`). The repo's
  `.aura/merge-queue.toml` turns it on with `cloud_build`, the folder
  that builds aura; this repo sets `repos/aura-harness`. Builds older
  than the key ignore it. The cache keeps at most 40 builds and 3 GiB,
  pruning the least recently used.
- When the hub's cloud build is stale and its source tree is clean at a
  commit the runner built, the hub adopts the runner's build instead of
  compiling one. It checks the build's blake3 digest and sha256 first.
- A new cloud machine fetches that build from the runner, which takes
  about a second, instead of uploading about 57 MiB from the user's
  computer, which took about 18 of a 26-second boot. Before the build
  runs, the machine checks its sha256 against the hub's own copy. Any
  miss falls back to the upload: no cached build, a runner asleep or
  off, a failed download or a hash mismatch. The boot fact
  `build source` says which one the machine used.
- The runner's node serves `GET /v1/builds/:build/packed`. A machine
  opens it only with that one build's capability, which is passed on
  stdin and never written to the machine's disk. No machine holds a
  credential that can publish builds.
