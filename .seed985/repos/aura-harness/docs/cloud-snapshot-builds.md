# Cloud snapshot builds

How a cloud member's machine gets its project snapshot without waiting
on a full precompile, what was chosen and why, and the numbers.
Code: `crates/engine/aura-engine-cloud/src/snapshots/`.

## The problem, measured

On 2026-12-12 at 19:50 UTC two members (RUS888, RUS889) sat in
"starting" for 20 minutes. Main had dropped `repos/z-billing`, which
changed the default build command, and only a lockfile change could
start from the last snapshot. So the start waited for a full build on
the base, on a 4 vCPU / 16 GiB builder:

| Phase | Time |
|---|---|
| Whole start (boot ended) | 1221 s; 1205 s of it in the snapshot stage |
| `cargo fetch && cargo test --workspace --no-run` in 5 workspaces | 1104 s, 1177 crates |
| Upload of the 55 MiB history bundle | 61 s |
| Save and ready | 24 s |

The `rust-toolchain.toml` bump earlier that day was the same: 997 s of
compile, 1344 crates, every start waiting. Builds on the last snapshot
after a lockfile change took 3 to 6 minutes (compile 203 to 370 s), but
they ran too rarely. aura.log showed only a build step's start and end,
so a slow build and a hung one looked the same.

## What a start does now

```mermaid
flowchart TD
  S[start needs project snapshot] --> C{record current?}
  C -- yes, full --> U[use it]
  C -- yes, light --> L1[use it; full build in background on it]
  C -- no --> F{last snapshot can host it?\nsame base, commit known, on boxd}
  F -- yes --> B[start from last; next builds in background]
  B --> W{same toolchain and under warm cap?}
  W -- yes --> WB[warm build on last, only new commits uploaded]
  W -- no --> CB[build on the base]
  F -- no --> D{default Cargo build?}
  D -- yes --> LB[light build: clone + cargo fetch] --> L1
  D -- no --> FB[full build, start waits]
```

- **Start from the last snapshot whenever it can host the member**
  (`reuse.rs`). Lockfile, build command, project set and toolchain
  changes no longer make anyone wait. The member's machine is made from
  the last snapshot, gets the commits since as on any start, and
  compiles what changed itself.
- **Light snapshot when nothing can host a start** (`light.rs`). The
  start waits for the project cloned and `cargo fetch` in each Cargo
  workspace (rustup installs the pinned toolchain then too): minutes, no
  compile. The full build follows in the background on the light
  snapshot and replaces it. A light snapshot whose full build isn't
  running (a hub that closed) gets one at the next start that reuses it.
  A custom build command, or a default build that runs no cargo
  (`npm ci`), is built in full while the start waits, as before: a
  command Aura doesn't write can't be cut in two.
- **Warm builds upload only the new commits** (`thin.rs`): a bundle of
  the target since the last snapshot's commit, or nothing when there are
  none, instead of the whole 55 MiB history (about a minute).
- **Every whole-history upload says why** (`project.rs`): an info line
  `uploading the project's whole history to the snapshot builder` with
  `project`, `bytes`, `size`, `commit` and `reason`: `on_base` (a build
  on the base), `resumed` (a builder a closed hub left), and for a build
  on the last snapshot `no_snapshot_commit`, `no_upstream` (built from
  HEAD, not `origin`'s target), `start_commit` (the project's first
  commit), `bundle_failed`, `other_commit` (bundled against another
  snapshot) or `not_bundled`.
- **Progress in aura.log** (`build/progress.rs`): an info line
  `snapshot build progress` with the builder, workspace, crates compiled
  (of about how many), `elapsed_s` and `quiet_s` (time since cargo last
  printed), at most every 30 s while cargo compiles, at every
  workspace's `Finished`, and at least every 60 s when cargo is silent.
  Builds run with cargo's progress bar on (`build/bar.rs`), so each line
  also has `units` (`1180/1210`) and `running`, what cargo is still
  building: a long silence reads as `librocksdb-sys(build)` or
  `aura(bin)`, not just a growing `quiet_s`.

## Decisions

| Lever | Decision | Why |
|---|---|---|
| Reuse the last snapshot incrementally | **Yes**, for any change on the same base | The biggest cut for the least risk: it already worked, it was just taken too rarely. |
| Don't make start depend on the precompile | **Yes**: start from the last snapshot, or a light one | No member waits on a full build. |
| Compile only what members need | **Partly**: a light snapshot compiles nothing; the full build still covers every workspace | Members work across the projects; precompiling all of them in the background costs no one a wait. |
| Bigger builder, only for the build | **No** | boxd restores a snapshot at the size it was taken (`api.proto`: "a restore keeps its size"), so members would be bigger and cost more. Moving `target/` to a smaller machine needs a boxd disk pinned to one worker or a multi-GB copy. |
| Shared compile cache (sccache) | **No** | Members would need the same `RUSTC_WRAPPER` or cargo's fingerprints differ and the precompile is wasted; it needs storage outside the snapshot and can't cache proc-macros or build scripts. |
| Profile or flag changes | **No** | They would make members' builds and tests differ from local and CI ones. |
| `STEP_TIMEOUT` (90 min), `BUILDER_TTL_SECS` (2 h) | **Unchanged** | Only background builds still run long; the TTL still bounds a closed hub's builder. |

Cloud mode needs no flag or separate build for any of it: the app always
builds light first (`SnapshotSettings::light_first`), and builders stay
in the one boxd account.

## Expected waits, after

| Case | Before | After (start waits for) |
|---|---|---|
| Main moved on, same base (lockfiles, build command, projects, toolchain) | warm path only for lockfiles; otherwise ~20 min | nothing: the last snapshot, machine create as usual |
| First build, new base, snapshot lost | ~20 min (full build) | light build: clone + fetch, a few minutes |
| Next snapshot after a change (background) | 3 to 6 min warm, ~19 min on the base | warm without the ~1 min history upload; on the base after a toolchain change, no one waiting |

## Binary refresh and first-turn timing

A different snapshot digest calls for checking the available build, not waiting
for a newer one. EXP215 waited 300,001 ms before VM creation and then used the
existing build anyway. The hub now refreshes in the background and offers the
checked bytes for installation before claim. A later idle update may require a
second install. A required base build still needs a usable binary; a cached
snapshot does not bypass the claim protocol. Only local builds have a script log.

Measure from the initial placement request (`CloudHub::place`, before snapshot
selection or VM creation) through the first `RemoteEvent::Done` from `run_turn`.
Starting at fork misses the entire regression. Run `cargo test -p aura-app --lib
request_through_first_turn_during_refresh -- --nocapture` for the disposable
fixture: an older cached snapshot, compatible simulated build, held remote
refresh, fake provider and in-process node with a mock model. Its wall time
includes placement, claim, record import and the first turn, not fixture setup.
It is **not** live boxd latency. For a live comparison use the same boundaries
and record separately when the refresh finishes.

### Live baseline before the fix (2026-12-13, `77707b665a2c`)

Seconds from `swarm.jsonl` assignment and first `turn_start`, joined by agent
with `boots.jsonl` start records. Pre-VM starts at boot begin and ends at the
start of `create`; the rebuild wait is **inside** that interval. All four
stalled before creation and then booted successfully. Recorded wait spans
are not necessarily the timer duration. The last column ends at turn start,
not model response or turn completion.

| Agent | Assignment to boot | Pre-VM | Of which rebuild | Create through boot end | Boot end to turn | Assignment to turn |
|---|---:|---:|---:|---:|---:|---:|
| RUS926 | 8.115 | 301.951 | 293.700 | 15.754 | 2.089 | 327.910 |
| RUS927 | 7.078 | 302.164 | 300.001 | 12.996 | 0.346 | 322.585 |
| ENG233 | 7.615 | 308.008 | 294.179 | 7.573 | 0.290 | 323.487 |
| EXP219 | 7.200 | 307.410 | 298.026 | 18.032 | 0.858 | 333.501 |

The patched disposable fixture measured 185 ms through first **completion**
with refresh still pending. This checks control flow, not a live speedup.

## Measuring on real boxd

The ignored test `tests/it/live_snapshot_builds.rs` replays the
2026-12-12 change on a disposable project: a first start (light
snapshot, then its full build), then main moved from `7c661f11` to
`34366012`. It prints `MEASURE` lines with each wait. It needs
`BOXD_API_KEY` and the hub's `~/.aura/cloud/snapshots.json`, refuses to
run unless that index's base is the one this code builds on (it never
builds a base), and deletes its builders and snapshot at the end. Run it
on the hub computer; cloud machines never hold the boxd key:

```sh
cd repos/aura-harness
AURA_LIVE_REPO=/path/to/clone cargo test -p aura-engine-cloud --test it \
  -- live_snapshot_builds --ignored --nocapture
```

## Measured after, on 2026-12-13

Read from a member machine (aura-rus901) restored from the snapshot of
main at `a248f721d`: its journal keeps every builder of the snapshot
chain (fork, `machine.env`, `snapshot.json`), its git packs show what
each upload carried and `target/` mtimes show what each compiled.

| Builder | Kind | Whole build | History | Compile |
|---|---|---|---|---|
| build-220447, 19:50 (before this change) | cold, on the base | 19.5 min | 58 MB, 64 s | 18m10s, 1449 units |
| build-8cde68, 00:00 | warm, on the last | 8m51s | 58 MB, 3m19s | 5m00s, 114 units |
| build-b91665, 01:05 | warm, on the last | 4m03s | 392 KB thin, 2 s | 3m53s, 93 units, 12 commits |

The member made from b91665's snapshot was forked at 01:10:28, its node
answered at 01:10:35 and its first turn ran at 01:10:43: no build in
its way. The 00:00 build still uploaded the whole history; the hub that
ran it predates the thin upload or fell back to it.

A cold build of `a248f721d`, replayed on the same 4 vCPU / 16 GiB shape
in a fresh clone with an empty `CARGO_HOME` and target directory:

| Step | Time |
|---|---|
| Clone | 1 s |
| `cargo fetch` in the 5 workspaces (the light build's work) | 10.7 s |
| Full build, 1210 crates | 1092 s: aura-api 49 s, aura-db 14 s, aura-gateway 89 s, aura-harness 939 s, zui 2 s |

A light build's wait is therefore the builder, the history upload
(1 to 3 minutes for 58 MB, set by the hub's uplink), the 11 s fetch and
the save. The full cold build stays about 18 minutes in the background:
its critical path is librocksdb-sys building RocksDB's C++ at opt-level
2 (`[profile.dev.package."*"]`), about 9 minutes, which every aura
crate after `rocksdb` waits on. Replayed through `progress.rs`, the
build logs 30 progress lines, never more than 69 s apart; cargo is
silent for 233 s during that C++ build and 126 s on the `aura` binary,
which `running` now names.
