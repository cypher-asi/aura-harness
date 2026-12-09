---
name: Speed up GitHub CI under 15 min
overview: Cut the per-PR wall clock of ci.yml, which today is set by a cold 18-20 minute test build, by making the test job's Rust cache actually get saved and restored, and by trimming the Actions cache budget the other jobs waste.
created_at: 2026-12-09T00:17:08Z
author: 8f036433fbdb15628dfec4ede8c7630eba6734e5dd30dde331bbd89fd7b537c6
model: claude/claude-opus-5-5
machine: aura-eng134-8f03
todos:
- id: measure
  content: Measure per-job and per-step CI time from real runs and a local --timings build
  status: pending
- id: edit
  content: Edit ci.yml and other workflows' rust-cache settings in both template and installed copies
  status: pending
- id: ship
  content: Ship through the merge queue, then read the after-timings from real Actions runs
  status: pending
---

# Speed up GitHub CI under 15 min

Cut the per-PR wall clock of ci.yml, which today is set by a cold 18-20 minute test build, by making the test job's Rust cache actually get saved and restored, and by trimming the Actions cache budget the other jobs waste.

## Todos

- [ ] Measure per-job and per-step CI time from real runs and a local --timings build
- [ ] Edit ci.yml and other workflows' rust-cache settings in both template and installed copies
- [ ] Ship through the merge queue, then read the after-timings from real Actions runs

<!-- end of generated header: edit below -->

## What the numbers say

Real runs on main and PRs (e.g. run 48190114375, PR 887): fmt 0.5 min, deny/audit/machete 0.5 min, hakari 1-1.5 min, clippy 2-2.5 min, MSRV 2.5-3.5 min, but `cargo test` 21-27 min. The jobs already run in parallel, so the test job alone is the wall clock.

Inside the test job the cargo build is 18m35s from scratch: `Swatinem/rust-cache` restored nothing. There is no `rust-test` cache entry at all, because rust-cache's save step only runs when the job succeeds and main's test job has been red. The repo's Actions cache is also at its 10 GB cap (10.7 GB, 29 entries): every PR's merge ref saves its own ~2.5 GB set (clippy, MSRV, deny, audit, machete), and deny/audit/machete cache ~190 MB each just to keep a `cargo install`ed binary.

## Changes

- Test job: `cache-on-failure: true`, so main saves its dependency build even while a test fails.
- Every `rust-cache` in the workflows saves only on `main` (`save-if`), PRs restore main's. That stops PRs from evicting main's caches out of the 10 GB budget.
- deny, audit, machete, hakari: install prebuilt binaries with `taiki-e/install-action` instead of `cargo install`, and drop their rust-cache. Same tools, same commands.
- A `concurrency` group that cancels a PR's superseded runs (never main's), so runners aren't spent on stale commits.
- Templates in `.github/ci-workflows/` and installed copies in `.github/workflows/` stay identical.

Every check keeps its command and flags; none is dropped or weakened.

## Measuring

Before: timings from existing runs. After: the PR's own run (cold, since its first test cache comes from main), then a run once main has saved the test cache. Local cold build with `--timings` on a 4-core box to see how much of the build is dependencies (cached) vs workspace crates (always rebuilt).
