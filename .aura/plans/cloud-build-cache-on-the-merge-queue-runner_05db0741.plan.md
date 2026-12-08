---
name: Cloud build cache on the merge queue runner
overview: After each landing, the merge queue runner builds and stores that commit's cloud binary on its own disk, keyed by build id. The hub adopts that build when its source tree sits clean at that commit, and new VMs download it from the runner in a second or two, falling back to today's upload on any miss or error.
created_at: 2026-12-06T03:27:46Z
author: 4c30c066ccca58656879898ba71ad095c846546825bd0ece51094bc3221bc002
model: claude/claude-opus-5-5
machine: aura-rus563-4c30
todos:
- id: cache-core
  content: Add build_cache module (types, store, prune, capability, fetch script, sidecar) and sha2 dep with hakari
  status: pending
- id: queue-config
  content: Add cloud_build key to merge-queue config and set it in .aura/merge-queue.toml
  status: pending
- id: publisher
  content: Runner publisher (build_cache/publish.rs) plus aura-node task, /v1/builds/{id}/packed route and capability auth
  status: pending
- id: adopt
  content: Hub adoption of a published build in snapshots/adopt.rs wired into CloudBuild
  status: pending
- id: fleet-fetch
  content: Fetch-or-fallback in stage_build via fleet/build_fetch.rs with tests
  status: pending
- id: docs
  content: Module docs, merge-queue-runner.md, software-factory.md, architecture.md, changelog
  status: pending
- id: gates-ship
  content: Run fmt, clippy, tests, file-size and hakari checks; measure fetch; git_ship
  status: pending
---

# Cloud build cache on the merge queue runner

After each landing, the merge queue runner builds and stores that commit's cloud binary on its own disk, keyed by build id. The hub adopts that build when its source tree sits clean at that commit, and new VMs download it from the runner in a second or two, falling back to today's upload on any miss or error.

## Todos

- [ ] Add build_cache module (types, store, prune, capability, fetch script, sidecar) and sha2 dep with hakari
- [ ] Add cloud_build key to merge-queue config and set it in .aura/merge-queue.toml
- [ ] Runner publisher (build_cache/publish.rs) plus aura-node task, /v1/builds/{id}/packed route and capability auth
- [ ] Hub adoption of a published build in snapshots/adopt.rs wired into CloudBuild
- [ ] Fetch-or-fallback in stage_build via fleet/build_fetch.rs with tests
- [ ] Module docs, merge-queue-runner.md, software-factory.md, architecture.md, changelog
- [ ] Run fmt, clippy, tests, file-size and hakari checks; measure fetch; git_ship

<!-- end of generated header: edit below -->

## How it works today

A member VM's boot (`VmFleet::provision_reported` in `fleet/provision.rs`) creates the machine, configures it, and when its snapshot has an older aura than the hub's cloud build (`ProvisionRequest::update_to`), calls `install_before_claim`. That calls `stage_build` in `fleet/build_upload.rs`, which gzips the hub's binary and uploads it from the user's computer through boxd (`upload_reported`, at most two at a time), unpacks it at `/tmp/aura.update`, checks it starts, installs it and restarts the node. `update_node` (`fleet/update.rs`) and the runner's own upgrade use the same `stage_build`. That upload is the 18 of 26 seconds.

The build id is the first 16 hex characters of the blake3 hash of the hub's cloud binary, `<cloud home>/bin/aura` (`snapshots::binary_digest`, `fleet::build_digest`). That file is built **on the user's computer** by `scripts/build-cloud-binary.sh`, which the hub runs on its own when the file is older than the hub's executable (`snapshots/cloud_build.rs`). The user runs main landings: the live runner's `/health` reports build `63a57ef9b46ab5a6` from `342ec8a09a7b`, the q1228 landing on main.

The merge queue lands on a runner machine per repo (`aura-queue-<tag>`, `queue_runner.rs`, `docs/merge-queue-runner.md`). The runner is a cloud node hosting `QueueRunner` (`aura-node` `handlers/cloud/queue.rs`), with a clone and a warm cargo cache on its disk. From a member VM its domain answers in about 10 ms (measured: connect 11 to 15 ms, `/health` 31 to 73 ms).

## The problem with keying by build id

A build made on the runner is never byte-identical to one made on the user's computer: paths, toolchain and native-or-container builds all go into the binary. If the runner only publishes its own builds, the user's build id would never be in the cache. So the hub must **adopt** the published build: when its source tree is clean at a commit the runner published, the hub downloads that build as its cloud build instead of compiling one. Its build id is then the cached build's id by construction, and VMs hit the cache. A dirty tree, a branch, or a commit the runner hasn't built yet still builds locally as today, and VMs fall back to the upload, which is the "local dev build" miss.

## Where the cache lives, and how it is keyed, authenticated and pruned

- **Location.** The cache is a directory on the runner machine's persistent disk, `{RUNNER_HOME}/{repo tag}/builds` (next to the runner's `repo` and `work`), served by the runner's node. No new cloud resource or credential is needed. A repo without a runner, with the runner off, or with its machine asleep simply misses.
- **Layout.** The directory holds `<build>.gz` files (gzip, as uploads are packed today), `index.json` with one `BuildRecord` per build (build id, full commit, sha256 of the unpacked binary, sizes, published and last-used times, and the build dir), the commit being built (`building`), and `key`: 32 random bytes, mode 0600, made on first use.
- **Keying.** Builds are keyed by build id (the same 16-hex blake3 digest the hub and nodes already use), and indexed by commit for adoption.
- **Publishing.** Publishing happens only on the runner and only writes its local disk. No publishing credential exists anywhere, so none can reach a member VM.
- **Reading.** The hub reads the cache with its boxd token (`provider.download` of `index.json`, `key` and `<build>.gz`), so adoption doesn't need the app's runner link. A member VM can only fetch with a per-build capability: `blake3::keyed_hash(key, build id)`. The hub computes it during adoption. It goes to the VM on the fetch command's stdin, as a curl header and never as an argument, and it opens only `GET /v1/builds/{build}/packed` for the build the VM is installing, which that VM gets anyway.
- **Pruning.** After each publish, the least recently used builds beyond 40, or beyond 3 GiB packed, are deleted; the newest is never pruned. Serving a build marks it used, so a build machines still fetch stays. A pruned build is a miss, and the VM falls back to the upload.

## Phase 1: the shared cache module

A new `aura-engine-cloud/src/build_cache/` module, with the design above as its module doc:

- `mod.rs` holds `BuildRecord`, `CacheIndex`, `cache_dir(&RunnerSpec)`, `capability(key, build)`, the limits, and `CachedBuild`, a sidecar `<cloud binary>.cache.json` that the hub writes when it adopts a build. The sidecar holds the build id, commit, sha256, the runner machine's name and the capability.
- `store.rs` is the blocking filesystem store: `open` (creates the key), `publish(commit, dir, binary path)` (digest, sha256, pack, tmp+rename, index, prune), `get`, `by_commit`, `touch`, `set_building`. Unit tests cover round-trips, LRU pruning and its limits, and a corrupt index that reads as empty.
- `fetch.rs` builds the VM's fetch script. curl gets the URL with `-H @-`, `--connect-timeout 3`, `--max-time 60` and a speed floor of 1 MB/s over 10 s. Then `gzip -dc` writes `/tmp/aura.update`, and `sha256sum -c` checks it against the sha256 the hub computed from **its own bytes**, not the cache's. Any failure removes the partial files.
- `sha2 = "0.10"` is added to `aura-engine-cloud`; it is already in the lockfile through `aura-auth-kit`. Then run `cargo hakari generate && cargo hakari manage-deps`.

## Phase 2: the runner publishes after each landing

- `aura-exec-merge-queue` `config.rs` gets the `cloud_build` key: the directory, relative to the repo's top, whose `scripts/build-cloud-binary.sh` builds aura's cloud binary. It adds `cloud_build_in(text)` like `preship_in` and a `KNOWN_KEYS` entry. Older builds log the unknown key and ignore it. This repo's `.aura/merge-queue.toml` sets `cloud_build = "repos/aura-harness"`, so other repos never try to build aura.
- `build_cache/publish.rs`: a `Publisher` that every 30 s reads the runner clone's `refs/remotes/origin/<target>` (read-only). When the tip is new and not in the index, and the tip's `.aura/merge-queue.toml` names `cloud_build`, it builds the tip in its own clone `builds/src`, made once from the runner clone and fetched from it by path, so it never touches the queue's refs or needs network credentials. It checks out the commit detached, cleans tracked changes (keeping ignored `target/`), and runs the script with `nice -n 19`, half the CPUs as cargo jobs, `AURA_GIT_SHA`, `AURA_CLOUD_BINARY_OUT` in the cache's staging folder, a 45-minute limit and `builds/build.log`. Then it publishes and prunes. Only the newest tip is ever built, so a burst of landings coalesces.
- `aura-node`: on cloud nodes one publisher task runs, which acts only while a runner is hosted (it peeks the queue slot each tick). `CloudNode` keeps the cache key once the publisher opens the cache. `authorize` accepts a bearer equal to `capability(key, id)` only on `GET /v1/builds/{id}/packed` (a new `Caller::BuildFetch`), and the route streams `<id>.gz` and touches the record.

## Phase 3: the hub adopts a published build

- New `snapshots/adopt.rs`, called by `CloudBuild` before it runs the script in the stale path only. A rebuild after a base build refused the binary always builds locally, so a refused cached build isn't adopted again.
- Adoption requires all of these: the source tree's `git status --porcelain -- .` is empty for the harness dir; HEAD and origin's slug are known; and the runner machine is found by its labels (`role=queue-runner`, `repo=<tag>`, this install).
- It reads `index.json`. If the runner is building HEAD right now, it polls for up to 10 minutes. With no record for HEAD, or a record from another build dir, it builds locally.
- It downloads `<build>.gz` (at most 256 MiB) and `key`. It unpacks, then checks that the blake3 digest equals the build id and the sha256 equals the record. Only then does it install through tmp+rename and write the sidecar. Any failure logs why and runs the script as today.
- `SnapshotBuilder::new` hands `CloudBuild` the provider and install id. Tests (fake provider, temp git repo) cover adoption on a hit, and the local build on a dirty tree, an unknown commit, a digest or sha256 mismatch, and a missing runner.

## Phase 4: VMs fetch, or fall back to the upload

- `stage_build` first calls a new `fetch_cached` (`fleet/build_fetch.rs`). It reads the sidecar the hub set on the fleet (`VmFleet::set_build_sidecar`, wired where `CloudHub` builds the fleet from the cloud binary's path). It proceeds only when the sidecar's build equals the digest being staged, and `provider.get(runner)` says the runner is running.
- It computes the sha256 of the bytes in hand (cached per digest, like `packed_build`), and runs the fetch script on the VM with the capability on stdin and a 90 s exec limit.
- On success the staged binary is in place and the existing check, install and restart steps follow unchanged. On any miss or error, the boot log says why (`no cached build`, `runner asleep`, `fetch failed: …`, `hash mismatch`) and today's upload runs. The fetch never returns an error to the boot.
- A boot fact `build source` reads `runner cache` or `upload` for the boot journal.
- Tests in `fleet/tests/build_cache.rs` cover a hit with no upload, a 404 miss, a hash mismatch, a sleeping runner, a missing sidecar and a sidecar for another build. The last five must upload, and in every case the claim happens only after the install.

## Docs, gates and measurement

- Module docs go in `build_cache/mod.rs`, `fleet/build_upload.rs`, `snapshots/cloud_build.rs` and `publish.rs`.
- `docs/merge-queue-runner.md` gets a §3 subsection "Cloud build cache". `docs/software-factory.md` gets a bullet under "A machine runs the hub's build", and `docs/architecture.md` gets a line for `build_cache/`.
- The changelog entry goes in `repos/aura-harness/changelog.d/<branch>.md`.
- Before shipping, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-engine-cloud -p aura-exec-merge-queue -p aura-node`, `bash scripts/check_file_size.sh`, and the hakari check.
- Measurement: this VM has no boxd API token, so whole boots can't be timed here. The report gives:
  - the packed size and the unpack and sha256 times of the real 142 MB `/usr/local/bin/aura`, measured here;
  - the throughput of an HTTPS fetch of that file through a boxd-proxied port, measured from this VM;
  - an estimate of the boot with the cache (about 8 s plus the fetch) against today's 26 s.

## Decisions

- **The cache lives on the merge queue runner's disk, and the hub adopts published builds.** The alternative, a separate object store, would need a bucket and credentials only the user can provide. Hub-side publishing would still upload once per build. Adoption also replaces the user's local cloud build when the tree is clean at a landed commit.
- **Only a clean tree at a published commit is adopted.** Anything else is a local build, and VMs upload as today.
- **Member VMs get a per-build capability, never a node token or publishing rights.**
- **The runner builds with `nice -n 19` and half the CPUs, newest tip only,** so landings keep priority.
- **Pruning is LRU with at most 40 builds and 3 GiB packed.**

## What could go wrong

- The runner can be asleep or off when a VM boots. That is a miss: upload, as today.
- A first build on a fresh runner is cold, roughly 5 to 10 minutes. A hub that pulls a commit before it is published builds locally, unless it catches the runner building that commit and waits.
- The publisher's build shares the runner with landing checks. Nice and the job cap bound its CPU, and it skips building when the clone's tip hasn't moved.
- The capability crosses into the VM only through exec stdin and is never written to its disk.
