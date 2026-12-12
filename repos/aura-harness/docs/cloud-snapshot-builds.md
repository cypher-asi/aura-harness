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
- **Progress in aura.log** (`build/progress.rs`): an info line
  `snapshot build progress` with the builder, workspace, crates compiled
  (of about how many), `elapsed_s` and `quiet_s` (time since cargo last
  printed), at most every 30 s while cargo compiles, at every
  workspace's `Finished`, and at least every 60 s when cargo is silent.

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

The "after" numbers of a real run have not been recorded yet: the change
was built on a cloud machine, which can't reach boxd's API. Add them to
the table above from the test's `MEASURE` lines.
