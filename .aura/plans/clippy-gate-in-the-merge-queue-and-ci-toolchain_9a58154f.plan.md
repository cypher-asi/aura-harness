---
name: Clippy gate in the merge queue and CI, toolchain pinned
overview: Make `.aura/queue-check.sh` run `cargo clippy --all-targets -- -D warnings` for every project an entry checks, fix the CI workflow templates so each project under `repos/` gets fmt, clippy and tests on the pinned compiler, and pin `rust-toolchain.toml` to 1.100.1 so new lints arrive only with a deliberate bump.
created_at: 2026-12-06T09:10:18Z
author: f1c486c5c6aed2dfe3abbe8c81f0fd1fe6dedc5f80624ba0870cf9a875a18e14
model: claude/claude-opus-5-5
machine: aura-rus617-f1c4
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: baseline
  content: Run and time clippy -D warnings in all five workspaces on 1.100.1; fix anything found
  status: pending
- id: pin
  content: Pin rust-toolchain.toml to 1.100.1; update README.md and PROGRESS.md mentions
  status: pending
- id: gate
  content: Add clippy_gate step to .aura/queue-check.sh for harness and each project, with AURA_QUEUE_CLIPPY switch and header docs
  status: pending
- id: tests
  content: Move stub cargo to stub_cargo.sh, add clippy arm and env vars, add queue_check/clippy.rs cases
  status: pending
- id: ci
  content: 'Update .github/ci-workflows: rustup toolchain install step, MSRV cargo +1.88.0, zui paths, new zui.yml; monorepo.md table'
  status: pending
- id: docs
  content: Rewrite merge-queue-runner.md clippy paragraph as Lints next plus Decided list; changelog fragment
  status: pending
- id: demo
  content: Throwaway clippy-warning demo through queue-check.sh and timing of leaf, core and replay runs
  status: pending
- id: verify
  content: Run queue_check tests, fmt, clippy and size check in the harness
  status: pending
- id: ship
  content: git_ship, post needs_user for install-ci-workflows.sh, report cost to COO2
  status: pending
---

# Clippy gate in the merge queue and CI, toolchain pinned

Make `.aura/queue-check.sh` run `cargo clippy --all-targets -- -D warnings` for every project an entry checks, fix the CI workflow templates so each project under `repos/` gets fmt, clippy and tests on the pinned compiler, and pin `rust-toolchain.toml` to 1.100.1 so new lints arrive only with a deliberate bump.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Run and time clippy -D warnings in all five workspaces on 1.100.1; fix anything found
- [ ] Pin rust-toolchain.toml to 1.100.1; update README.md and PROGRESS.md mentions
- [ ] Add clippy_gate step to .aura/queue-check.sh for harness and each project, with AURA_QUEUE_CLIPPY switch and header docs
- [ ] Move stub cargo to stub_cargo.sh, add clippy arm and env vars, add queue_check/clippy.rs cases
- [ ] Update .github/ci-workflows: rustup toolchain install step, MSRV cargo +1.88.0, zui paths, new zui.yml; monorepo.md table
- [ ] Rewrite merge-queue-runner.md clippy paragraph as Lints next plus Decided list; changelog fragment
- [ ] Throwaway clippy-warning demo through queue-check.sh and timing of leaf, core and replay runs
- [ ] Run queue_check tests, fmt, clippy and size check in the harness
- [ ] git_ship, post needs_user for install-ci-workflows.sh, report cost to COO2

<!-- end of generated header: edit below -->

## Why clippy errors reach main

The queue's check (`.aura/queue-check.sh`, called by `.aura/merge-queue.toml` for `build`, `test` and `preship`) runs rustfmt, the 500-line size check, the build and the tests, but never clippy; its header (lines 74-75) and `repos/aura-harness/docs/merge-queue-runner.md` (around line 1045) say "CI keeps that gate". The installed `.github/workflows/ci.yml` still runs `cargo clippy --workspace` from the repo's top, where there is no `Cargo.toml` since the `repos/` move, so it lints nothing. The fixed per-project workflows already exist as templates in `.github/ci-workflows/` (`ci.yml` for the harness, `gateway.yml`, `aura-db.yml`, its workflow), because agents cannot push `.github/workflows/`; the user installs them with `bash scripts/install-ci-workflows.sh` (docs/monorepo.md 10.10), and that has not happened yet. zui has no template at all. Finally `rust-toolchain.toml` (the only toolchain file, at the top) says `channel = "stable"`, so each Rust release can add lints to an unchanged main. The local stable is rustc 1.100.1, which COO2 reports main is clean on.

## The queue gate

Add a lint step to `.aura/queue-check.sh`, run after the format and size checks and before Postgres or any build, so a lint failure fails in a check-mode compile instead of after a full build. It runs in both the `build` and `test` checks, like the format check: the queue runs `build` first, so the `test` run is a cached replay costing seconds, and the pre-ship check (which runs only `test`) catches lint errors on the agent's side too.

- The harness runs `cargo clippy --all-targets <selection> -- -D warnings` from `repos/aura-harness`, with the same `-p` selection (or `--workspace`) the build uses, so an entry lints only the crates it changes and their dependents.
- The gateway, aura-db, zui and the old billing service each run `cargo clippy --all-targets --manifest-path repos/<p>/Cargo.toml --workspace -- -D warnings` when their check runs, using the same flags as their build so the cache is shared: aura-db under `env SQLX_OFFLINE=true`, the old billing service with `--all-features`. A project with no `Cargo.toml` is skipped, as its build already is.
- `-D warnings` goes after `--` to clippy-driver, not into `RUSTFLAGS`, so it never invalidates the build cache. Clippy's check-mode units live in the same target folder as the queue's warm cache: the first run checks the dependencies once, and later runs re-lint only what changed.
- A new helper, `clippy_gate`, prints the command, runs it through the existing `cargo_build` wrapper (so stale incremental state gets the same one retry), and on failure ends with a line the queue quotes: `queue-check: <project>: clippy failed: fix the warnings above (cargo clippy --workspace --all-targets -- -D warnings in repos/<p>), commit and ship again`. Without clippy installed it exits 127, the code the queue reads as runner trouble, as the format check does.
- `AURA_QUEUE_CLIPPY=0` switches it off, and the queue's diagnosis reruns of named tests (`AURA_QUEUE_TESTS`) skip it. Docs-only entries lint nothing.
- A warning already on the target is not tolerated (unlike rustfmt's "note" path): with the toolchain pinned, a new warning can only come from code or from a toolchain bump, and a bump changes `rust-toolchain.toml`, which runs every project's full check, so the bump itself has to fix the warnings.
- Rewrite the script's header paragraph about clippy and list the new switch.

## Tests for the script

The script's tests live in `repos/aura-harness/tests/it/queue_check/`. They run the script against a stub `cargo` that records every call, and many cases assert the exact list of calls. To keep those cases unchanged, the stub treats `clippy` as it treats `fmt`: it passes without recording anything unless a case asks for it.

- `mod.rs` is at 496 lines, so move `STUB_CARGO` into `tests/it/queue_check/stub_cargo.sh`, loaded with `include_str!`. Add a `clippy` arm: `--version` passes unless `QUEUE_CHECK_NO_CLIPPY` is set; under `QUEUE_CHECK_CLIPPY_WARNS` it records the call, prints a clippy error and exits 101; it records the call under `QUEUE_CHECK_RECORD_CLIPPY`; otherwise it passes without recording.
- Add the new variables and `AURA_QUEUE_CLIPPY` to the `env_remove` list in `Repo::check_status`.
- Add `tests/it/queue_check/clippy.rs`, a table-driven module registered in `mod.rs`. It covers: a harness crate change lints the picked crates before the build or test; each other project gets its clippy with its manifest path (the old billing service with `--all-features`); a warning fails the check with the quoted fix line and runs no build; `AURA_QUEUE_CLIPPY=0`, `AURA_QUEUE_TESTS` and docs-only entries run no clippy; a missing clippy exits 127.

## Pinning the toolchain

Set `channel = "1.100.1"` in `rust-toolchain.toml`, keeping the components and profile, and rewrite its comment. The new comment says main is clippy-clean on this version, a bump is a deliberate change that runs every project's full check in the queue, and the MSRV (1.88.0, in the harness `Cargo.toml`) is checked separately in CI. The build cache survives the switch: cargo fingerprints the compiler by its version output, which is the same for `stable` and `1.100.1`. rustup installs the pinned version on first use: once per machine, about a minute. Update the one-line mention in `README.md` and the stale "uses stable" lines in `repos/aura-harness/docs/PROGRESS.md`.

## CI workflows

Edit the templates in `.github/ci-workflows/`, not `.github/workflows/`, which agents can't push.

- Replace every `dtolnay/rust-toolchain@stable` step with a `rustup toolchain install` step run from the top. With no argument it installs the active toolchain from `rust-toolchain.toml`, components included, so CI lints with the same compiler as the queue and a bump needs editing one file only.
- In the harness `ci.yml` MSRV job, keep installing 1.88.0 but run `cargo +1.88.0 check ...`. Otherwise the toolchain file overrides the installed default and the job silently checks 1.100.1, as it already does today with `stable`.
- Add `repos/zui/**` to `ci.yml`'s `paths`, because the harness uses zui by path.
- Add `.github/ci-workflows/zui.yml` running fmt, `clippy --workspace --all-targets --locked -- -D warnings` and tests in `repos/zui`, shaped like `gateway.yml`.
- Add the zui row to the workflow table in `docs/monorepo.md` 10.10 and note the pinned toolchain step.

Installing the templates stays the user's job: post a `needs_user` in the channel asking them to run `bash scripts/install-ci-workflows.sh` and merge its PR. Until then GitHub keeps running the old root-level `ci.yml`.

## Docs and decisions

In `repos/aura-harness/docs/merge-queue-runner.md` §7, replace the "Clippy is left out on purpose ... CI keeps that gate" paragraph with a "Lints next" subsection. It covers what runs, per project and flags, when it is skipped, the failure line, the exit 127 case, and the measured cost. Add a short "Decided (COO2, 2026-12-06)" list recording the three decisions: clippy in the queue check for every workspace under `repos/`, CI per project from `.github/ci-workflows/`, and the toolchain pinned to 1.100.1 with deliberate bumps only. Add a changelog fragment, `repos/aura-harness/changelog.d/clippy-gate-in-queue-and-ci-rus617.md`, with a `### ` title and `##### Changed`.

## Verifying, measuring and shipping

- Before pinning, run `cargo clippy --workspace --all-targets -- -D warnings` in each of the five workspaces, using the script's flags, and time each one. Fix anything it finds in the same branch. Also run the harness once with `--all-features`, as CI will.
- Run the throwaway demo. On a scratch branch, add an obvious clippy warning to a leaf harness crate, commit it, and run `AURA_QUEUE_BASE=<branch tip> bash .aura/queue-check.sh build`. Record that it fails at the clippy step with the fix line, then delete the scratch branch. That run also gives the warm cost of linting one leaf crate. Time a no-change rerun (the `test` replay) and a change to a core crate with many dependents too.
- Run `cargo test -p aura --test it queue_check::` and `queue_check_postgres::`, then `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` in the harness. Run `bash scripts/check_file_size.sh`.
- Ship with `git_ship`. Because the entry changes `.aura/queue-check.sh` and `rust-toolchain.toml`, both the pre-ship check and the queue run every project's full check, now including clippy. That run is the proof that main still passes.
- Report to COO2: the gate's cost (cold, one leaf crate, core crate, replay), the demo output, and the pending user step for the CI workflows.

## What could go wrong

- If a runner's rustup has auto-install turned off, the first cargo call fails because 1.100.1 is not installed. My entry is the first check that needs it, so it would fail before landing rather than after. The fix would be adding `rustup toolchain install` to the runner snapshot.
- The first lint on a cold cache checks every dependency once, which adds minutes to that one run. It stays well inside the 40-minute check limit and the 10-minute silence limit, since cargo keeps printing `Checking` lines.
