---
name: Runner /health reports build and boot time
overview: Make the node's unauthenticated /health report the commit and digest it was built from and when it (and its machine) booted, and show the runner's build on the HOST tab's MERGE QUEUE RUNNER row so a runner behind the hub is visible at a glance.
created_at: 2026-12-04T06:39:48Z
author: c8521c60bbd5a8d0b5199616b46a89a0a2253c4bede9cb1db06bd89f40d73492
model: claude/claude-opus-5-5
machine: aura-rus339-c852
todos:
- id: start
  content: git_start_task for the runner health build/boot task
  status: pending
- id: node-build-info
  content: Add aura-node build_info module (stamp, git_sha, mark_started, btime) and cloud_node::build::cached
  status: pending
- id: health-handler
  content: Extend /health with git_sha, build, started_at, uptime_secs, machine_booted_at; call mark_started in Node::run
  status: pending
- id: stamp-wiring
  content: aura_app::git_sha(), use it in boot record, stamp in aura-cli run_headless; pass AURA_GIT_SHA in build-cloud-binary.sh
  status: pending
- id: hub-health
  content: Add NodeHealth and NodeClient::health in node_client/health.rs with tests
  status: pending
- id: host-row
  content: Move status.rs tests out, add RunnerBuild/build label, read health in link_to, RunnerRow.build and renderer
  status: pending
- id: tests
  content: Add node /health, build_info, status and host_tab tests
  status: pending
- id: docs
  content: Update merge-queue-runner.md, roadmap item 4, api.md, and add changelog entry
  status: pending
- id: verify
  content: Run fmt, clippy, crate tests, file-size and invariants checks
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Runner /health reports build and boot time

Make the node's unauthenticated /health report the commit and digest it was built from and when it (and its machine) booted, and show the runner's build on the HOST tab's MERGE QUEUE RUNNER row so a runner behind the hub is visible at a glance.

## Todos

- [ ] git_start_task for the runner health build/boot task
- [ ] Add aura-node build_info module (stamp, git_sha, mark_started, btime) and cloud_node::build::cached
- [ ] Extend /health with git_sha, build, started_at, uptime_secs, machine_booted_at; call mark_started in Node::run
- [ ] aura_app::git_sha(), use it in boot record, stamp in aura-cli run_headless; pass AURA_GIT_SHA in build-cloud-binary.sh
- [ ] Add NodeHealth and NodeClient::health in node_client/health.rs with tests
- [ ] Move status.rs tests out, add RunnerBuild/build label, read health in link_to, RunnerRow.build and renderer
- [ ] Add node /health, build_info, status and host_tab tests
- [ ] Update merge-queue-runner.md, roadmap item 4, api.md, and add changelog entry
- [ ] Run fmt, clippy, crate tests, file-size and invariants checks
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How it works today

`health_handler` in `crates/surface/aura-node/src/gateway/middleware/handlers.rs` reads `git_sha` from the runtime variable `AURA_HARNESS_GIT_SHA`. Only the Docker images set that variable, so the merge queue runner (started by systemd as `aura run --ui none`, see `queue_runner/boot.rs`) always reports `git_sha: null` and nothing about when it booted.

The commit is already known at build time. `crates/surface/aura-app/build.rs` stamps `AURA_GIT_SHA` with `rustc-env`, but that only reaches the `aura-app` crate. The node's code lives in `aura-node`, which sits below `aura-app`, so it can't read the stamp. I won't give `aura-node` a build script of its own: that would make it rebuild, along with everything above it, every time HEAD moves. It would also add a new declared git exception to `docs/invariants.md` and `scripts/check_invariants.sh`. Instead, the top of the binary passes the stamp down when it starts the node.

The hub already compares the runner's build against its own cloud build at claim time (`StartedRunner::outdated`, a blake3 digest), but the HOST row never shows it.

## Node side: what /health reports

I'll add a module `crates/surface/aura-node/src/build_info.rs` that owns the node's identity:

- `pub fn stamp_git_sha(sha: &str)` keeps the build's commit in a `OnceLock`, and the first call wins. `aura-node`'s lib re-exports it.
- `git_sha()` returns the stamped commit. If nothing was stamped, it falls back to `AURA_HARNESS_GIT_SHA` so the Docker images keep working. A value is used only if it is 7 to 40 ASCII hex digits; anything else gives `null`.
- `mark_started()` records the wall-clock and monotonic start, and reads the machine's boot time once from `/proc/stat` (`btime`). That read happens only at startup and is a tiny procfs read, never on the request path. Off Linux, or if the read fails, the boot time is `None`. `Node::run` (`node/mod.rs`) calls it first. A router built without `Node::run`, as in tests, initialises it lazily.
- A pure `parse_btime(&str) -> Option<i64>` function gets unit tests.

`crates/surface/aura-node/src/cloud_node/build.rs` gets `cached()`, which returns the digest only if it has already been read (`OWN.get()`). `/health` never hashes the executable on the request path.

`/health` keeps every existing field and adds the following. All of them are additive, so older readers are unaffected:

| Field | Meaning |
|---|---|
| `git_sha` | Commit the binary was built from (12 hex digits from `build.rs`), else the Docker variable, else `null` |
| `build` | blake3 digest of the executable, as the hub compares it (cloud nodes, once read), else `null` |
| `started_at` | When this node process started, RFC 3339 UTC |
| `uptime_secs` | Seconds since then (monotonic) |
| `machine_booted_at` | When the machine booted (Linux `btime`), RFC 3339 UTC, else `null` |

None of these are secret: a public commit, a file digest and two times. The handler's doc comment will say so. `started_at` compared with `machine_booted_at` tells a node restart (watchdog, crash) apart from a reboot.

## Passing the stamp in

- `crates/surface/aura-app/src/lib.rs` gains `pub fn git_sha() -> Option<&'static str>`, which is `option_env!("AURA_GIT_SHA")` with empty values filtered out. `event_loop/cloud/boot/record.rs` will use it instead of its own `option_env!`.
- `run_headless` in `crates/surface/aura-cli/src/runner/mod.rs` (the runner's `aura run --ui none` path) calls `aura_node::stamp_git_sha` with it before `Node::new`.
- `scripts/build-cloud-binary.sh` computes `git -C "$ROOT" rev-parse --short=12 HEAD`. It passes the result as `AURA_GIT_SHA` to the native build, and with `-e` to the Docker build. The container mounts only `repos/aura-harness`, without the monorepo's `.git`, so `build.rs` couldn't stamp the binary there. `build.rs` already prefers `AURA_GIT_SHA` from the environment.

## Hub side: the runner's build on the HOST tab

- `crates/engine/aura-engine-cloud/src/hub/node_client/health.rs` (new) adds `NodeHealth`. Every field is optional with `#[serde(default)]`, so an older node's answer still parses. It also adds `NodeClient::health()`, which uses the existing `read` path (HTTP or boxd exec) with a short timeout. `node_client.rs` is at 496 lines, so it only gains `mod health;` and a `pub use`.
- `crates/surface/aura-app/src/event_loop/factory/runner/start.rs`: `link_to` reads the runner's health before handing the client to `RunnerLink`, through a small helper so the function stays short. It stores `git_sha` and `outdated` on the runner's status and logs the commit and `started_at` in its "lands on its cloud runner" line. A failed read leaves the build unknown, logged at debug. Each recycle goes through `link_to` again, so the row follows upgrades.
- `crates/surface/aura-app/src/event_loop/factory/runner/status.rs` gains a `RunnerBuild` value and `Shown::built`. `row()` fills the new `RunnerRow.build`, for example `build 0cc721d3a1e4` or `build 0cc721d3a1e4, not this app's 2e0123be9d98`. The second form appears when `outdated` is set, with this app's commit from `crate::git_sha()`. An unknown commit shows as `build unknown`. The swarm journal's `queue_runner_started` record carries the commit too. The file is 482 lines, so its in-file tests move to `runner/status/tests.rs` first.
- `crates/ui/aura-ui/src/host.rs`: `RunnerRow` gains `build: String` with `#[serde(default)]`. `crates/ui/aura-ui-terminal/src/renderer/host_tab/mod.rs` shows it after the state when it isn't empty.

## Tests

- In `aura-node`, `gateway/tests/health_and_tx.rs` checks that `/health` without a token returns a stamped `git_sha`, a parseable `started_at`, a numeric `uptime_secs`, and the `build` and `machine_booted_at` keys. Unit tests in `build_info.rs` cover `parse_btime` and the hex check, table-driven.
- In `aura-engine-cloud`, `NodeClient::health` is tested against a local axum node, once with a new answer and once with an old answer that has none of the new fields.
- In `aura-app`, the status tests are table-driven over the commit (known or unknown) and `outdated`, and check the row's `build` label.
- In `aura-ui-terminal`, the runner row test checks that the build appears in the row's detail.

## Docs and changelog

- `docs/merge-queue-runner.md`: the HOST row bullet mentions the build. A short subsection in §3 explains how to read the runner from outside: `curl https://<machine>/health`, then compare `git_sha` with `git rev-parse --short=12 origin/main`, and compare `started_at` with `machine_booted_at` to tell a node restart from a reboot.
- `docs/merge-queue-roadmap.md` item 4: the "Wanted" sentence becomes "Done", with how to read the fields for the reboot check.
- `docs/api.md`: the `/health` row lists the new fields.
- A changelog entry goes in `repos/aura-harness/changelog.d/<branch suffix>.md`, named after the branch `git_start_task` creates.

## Checks

Run these from `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-node --lib health`, `cargo test -p aura-engine-cloud --lib node_client`, `cargo test -p aura-app --lib runner::status`, `cargo test -p aura-ui-terminal --lib host_tab`, `bash scripts/check_file_size.sh` and `bash scripts/check_invariants.sh`. No dependencies change, so hakari is untouched. Ship with `git_ship`.

## Decisions

- **The stamp comes from `aura-app` at startup, not from a build script in `aura-node`.** This avoids rebuilding the workspace on every commit and adding a new git exception. Cost: the standalone `aura-node` binary still reports only the Docker variable.
- **Boot is reported three ways:** node start, uptime and machine boot. Together they answer "did it reboot?" without access to the machine.
- **The HOST row compares against this app's build**, using the digest-based `outdated` flag the supervisor already acts on. It does not compare against origin/main, which the app doesn't fetch for this. The docs explain how to check against main by hand.

## Also noticed (for the report)

`aura-agent-trace`'s `harness_version()` reads `option_env!("AURA_GIT_SHA")`, but the stamp only reaches `aura-app`, so trace bundles never carry the commit unless the variable is set at build time. I'll report it and leave it unchanged.
