---
name: 'I8: queue checks in the jail, members without workflows'
overview: The cloud merge queue runner runs every build, test and pre-ship check as the `aura-build` user in a systemd sandbox with no network, its own clone and no path to the runner's GitHub placeholder; members' GitHub tokens lose `workflows`, which only the runner's own token keeps.
created_at: 2026-12-11T23:20:59Z
author: d5fa1e063155ca1aef883a898c437ffad544aae2919ebf87c7e50f4720b6c548
model: claude/claude-opus-5-5
machine: aura-rus853-d5fa
todos:
- id: tokens
  content: 'Part B: member tokens without workflows; land token and AURA_GHQ_ secret for the runner, attach on found runners, claim fallback; tests'
  status: pending
- id: jail-core
  content: 'Part A: checks::jail module (layout, provisioning, prepare and check units, env, toolchain reader, unit guard) with unit tests'
  status: pending
- id: jail-plumb
  content: Plumb the jail through GitIntegrator, pipeline, diagnose, settle, runner pre-ship, QueueRunner start, RunnerSpec, node start_runner, hub config AURA_QUEUE_JAIL
  status: pending
- id: script
  content: queue-check.sh offline handling, rust-toolchain wasm32 target, hub disk cleanup of jail caches
  status: pending
- id: live-test
  content: Ignored systemd test plus a full jailed run of queue-check build and test on this machine
  status: pending
- id: docs
  content: 'Docs: merge-queue-runner.md, cloud-isolation.md I8 decisions, README workflows note, changelog fragment'
  status: pending
- id: ship
  content: fmt, clippy, crate tests, git_ship, report what the user must do
  status: pending
---

# I8: queue checks in the jail, members without workflows

The cloud merge queue runner runs every build, test and pre-ship check as the `aura-build` user in a systemd sandbox with no network, its own clone and no path to the runner's GitHub placeholder; members' GitHub tokens lose `workflows`, which only the runner's own token keeps.

## Todos

- [ ] Part B: member tokens without workflows; land token and AURA_GHQ_ secret for the runner, attach on found runners, claim fallback; tests
- [ ] Part A: checks::jail module (layout, provisioning, prepare and check units, env, toolchain reader, unit guard) with unit tests
- [ ] Plumb the jail through GitIntegrator, pipeline, diagnose, settle, runner pre-ship, QueueRunner start, RunnerSpec, node start_runner, hub config AURA_QUEUE_JAIL
- [ ] queue-check.sh offline handling, rust-toolchain wasm32 target, hub disk cleanup of jail caches
- [ ] Ignored systemd test plus a full jailed run of queue-check build and test on this machine
- [ ] Docs: merge-queue-runner.md, cloud-isolation.md I8 decisions, README workflows note, changelog fragment
- [ ] fmt, clippy, crate tests, git_ship, report what the user must do

<!-- end of generated header: edit below -->

## The problem today

`aura-exec-merge-queue` `checks/mod.rs` runs each check as `sh -c` in the runner's worktree, as the node's user, with the node's whole environment. On the runner that user's home holds the repository's `bxds_` placeholder (`~/.config/aura/git-credentials`, `gh`'s hosts file), boxd exports it in login shells, and the machine's egress swaps it for a write token. Any branch's tests can therefore push to the repository. Members and the runner also share one GitHub secret (`AURA_GH_<install>_<repo>`) minted with `workflows: write`.

## Part A: checks in the jail

A new `checks::jail` module in `aura-exec-merge-queue` (`CheckJail`), modelled on the build jail (`aura-engine-cloud` `build_cache/jail.rs`), which it shares its sandbox settings with.

- **Layout** under `/var/lib/aura-build/checks/<ns>/` (one per runner work folder): `source/`, a bare repository the node owns and the build user can only read, first made with `git clone --bare --local` from the runner's clone (hardlinked, no copy), with gc and auto-gc off; `work/`, owned by `aura-build`: `cargo/` (CARGO_HOME), `trees/<key>/` (one clone per node tree: the queue's worktree and each pre-ship slot, objects shared with `source/` through `alternates`), `targets/<name>/` (one build cache per node cache, by its folder's name) and `home/`.
- **Per check** the node pushes the tree's `HEAD`, and the commits `AURA_QUEUE_BASE` and `AURA_QUEUE_TIP` name, to `source/` under `refs/check/<key>/*` (`--no-verify`, hooks off). Then two transient units run as `aura-build` (`sudo -n systemd-run`, same properties as builds, `ProtectHome`, `ProtectProc=invisible`, environment from nothing):
  1. *Prepare*, with network, running nothing of the tree's: fetch the refs into the tree's clone, check out the commit, clean it, install the toolchain the node read from `rust-toolchain.toml` (channel, components and targets; only plain names pass) when it lacks any of it, and `cargo fetch` each `Cargo.lock` workspace from `/`. A failure here is the runner's trouble (the check "could not start"), so the queue holds instead of failing the entry.
  2. *Check*, with `PrivateNetwork=yes` (loopback only, no GitHub, no boxd metadata, no node API) and `CARGO_NET_OFFLINE=true`: `sh -c <command>` in the tree, only `work/` writable. Its output goes to the node's log as today, so the silence and total limits, notes and failure tails work unchanged.
- The node maps `CARGO_TARGET_DIR` to `targets/<name>/` and passes the queue's own variables (`AURA_QUEUE_*`, `CI`, `INSTA_UPDATE`) through; nothing else of its environment. A dropped or cut-off check stops its unit (`systemctl stop`), and `RuntimeMaxSec` backs that up.
- The node copies the check tools it has (cargo-nextest, cargo-machete, cargo-deny, cargo-hakari) into the jail's root-owned `bin/` at provisioning. The jail tells the script it is offline (`AURA_QUEUE_OFFLINE=1`): no tool installs, the website's `npm ci` is skipped with a note, and the Docker socket is hidden so live Postgres suites skip with the existing note (CI still runs them).
- The settle step's "again on a clean cache" clears the jail's cache through the check unit itself (a flag the check script acts on before the command), since the node can't delete the build user's files.
- **Plumbing.** `GitIntegrator::with_check_jail`, `PreshipJobs`, and `QueueRunner::start_confined` take an optional jail; every queue check site (`checking`, `pipeline`, `diagnose`, `settle`, runner pre-ship) passes it. `RunnerSpec` gains `checks: Confinement` (`jail` by default, also for a saved spec without the field). The node starts runners with `CheckJail::system()` unless the spec says `unconfined`; the hub sends `unconfined` only when `AURA_QUEUE_JAIL=0` is set (aura-config `QueueRunnerConfig`). Local hubs and agents' own pre-ship checks are unchanged.
- The hub's boot-time disk cleanup also clears the jail's check caches (with `sudo -n`).

## Part B: members' tokens without `workflows`

- `GithubApp`: `mint`/`mint_id` (members) ask `contents` and `pull_requests` write only; a new `mint_land` (the runner) asks those plus `workflows`, dropping it when the installation doesn't grant it, as today.
- `RepoAccess::Land` and `RepoSync::lander()`, a twin like `reader()`, keep the runner's token in its own secret `AURA_GHQ_<install>_<repo>` (`names::repo_land_secret`, accepted by `is_repo_secret`), ticked with the others.
- The runner's machine lists the land secret (attached to a runner found from before), and its claim names it. A claim an older runner node refuses is made again with the members' secret, so an old runner keeps landing until its upgrade.

## Tests

- Unit tests: the jail's commands, properties, environment and path mapping; the toolchain reader; the spec default; permissions per access; secret names; the runner's secrets and claim fallback with the fake provider.
- An `#[ignore]` test, run on this boxd machine (a disposable setup, not the live runner), that provisions the jail and runs a check that tries to read the placeholder files, the node's home and the network, and must fail to; plus one full run of this repo's `.aura/queue-check.sh build` and `test` in the jail to prove the real checks pass offline.

## Decisions

- Checks get their own clone in the jail, not a bind of the node's worktree: a writable bind would let a check plant git hooks the node then runs.
- The check step has no network at all rather than a GitHub IP block (GitHub's ranges move; boxd's egress is a transparent proxy). The cost: the website's npm check and live Postgres suites don't run in the queue; CI still runs them. A node-started Postgres handed to the jail over a socket is the follow-up.
- No unconfined fallback when the jail can't be made: the queue holds as for any runner trouble, and the upgrade probation rolls a build back after three such runs. `AURA_QUEUE_JAIL=0` on the hub is the switch off.
- Per-owner `AURA_GH_` names are deferred: every owner's members get the same token, so separate names change no reach; recorded in the doc.
- The doc `docs/cloud-isolation.md` gets an I8 section with these choices once RUS850's branch has landed; otherwise this branch adds them to `merge-queue-runner.md` and a note for the doc.
