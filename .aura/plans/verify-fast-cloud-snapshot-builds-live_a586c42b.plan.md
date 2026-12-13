---
name: Verify fast cloud snapshot builds live
overview: 'Measure, on current main, the cold and warm project snapshot builds, a new cloud member''s wait and the build progress logging, then close the gap that is found: cargo''s long silent stretches leave the progress log unable to tell a slow build from a stuck one.'
created_at: 2026-12-13T01:43:27Z
author: f620b09afcbe841d09682c47b7fc49282d67f9d0fce83ac10529ef7562f39650
model: claude/claude-opus-5-5
machine: aura-rus901-f620
todos:
- id: measure
  content: Measure live builder chain, member start and a cold replica build on current main
  status: pending
- id: drawn
  content: LineSplitter/BootOutput drawn() for cargo's redrawn progress line, with tests
  status: pending
- id: watch
  content: Watching parses cargo's Building bar; progress log gains units and running; env exported for watched builds
  status: pending
- id: docs
  content: Record numbers in docs/cloud-snapshot-builds.md and changelog.d entry
  status: pending
- id: ship
  content: fmt, clippy, tests for aura-engine-cloud; git_ship
  status: pending
---

# Verify fast cloud snapshot builds live

Measure, on current main, the cold and warm project snapshot builds, a new cloud member's wait and the build progress logging, then close the gap that is found: cargo's long silent stretches leave the progress log unable to tell a slow build from a stuck one.

## Todos

- [ ] Measure live builder chain, member start and a cold replica build on current main
- [ ] LineSplitter/BootOutput drawn() for cargo's redrawn progress line, with tests
- [ ] Watching parses cargo's Building bar; progress log gains units and running; env exported for watched builds
- [ ] Record numbers in docs/cloud-snapshot-builds.md and changelog.d entry
- [ ] fmt, clippy, tests for aura-engine-cloud; git_ship

<!-- end of generated header: edit below -->

## What was measured

This machine (aura-rus901, 4 vCPU / 16 GiB, the builder shape) was restored from the project snapshot built for main at `a248f721d`. Its journal holds every builder in the snapshot chain, and the git packs and the `target/` mtimes show what each build did:

| Builder | Kind | Total | History upload | Compile |
|---|---|---|---|---|
| build-220447 (19:50, before #1022) | cold, on base | 19.5 min | 58 MB full, 64 s | 18m10s, 1449 units |
| build-8cde68 (00:00) | warm on last | 8m51s | 58 MB full, 3m19s | 5 min, 114 units |
| build-b91665 (01:05) | warm on last | 4m03s | 392 KB thin, 2 s | 3m53s, 93 units |

This member was forked from b91665's snapshot at 01:10:28, its node was up at 01:10:35 and its first turn ran at 01:10:43.

A replica of the cold build on current main, run in a fresh clone with an empty `CARGO_HOME` and target dir, took 1 s to clone, 10.7 s to fetch (that is the light snapshot's work) and 1092 s for the full build (1210 crates). Replaying its timestamped output through the rules in `progress.rs` gives a progress line at least every 69 s. But cargo stays silent for 233 s while librocksdb-sys builds RocksDB's C++, which holds up every aura crate after it, and for 126 s on the `aura` binary. In those stretches the log shows only a growing `quiet_s` with the crate count unchanged, which is exactly how a hang looks.

## The fix

- Run watched project builds with `CARGO_TERM_PROGRESS_WHEN=always` and a fixed width, exported in `run_command`'s wrapper. The command string, and so the snapshot fingerprint, stays the same.
- Give `LineSplitter` and `BootOutput` a `drawn()` method that returns the line cargo is redrawing (the last segment ended by `\r` that no `\n` has closed yet). Plain `Compiling` and `Finished` lines are untouched, because `clean_line` already keeps the last drawn segment.
- `Watching` reads cargo's `Building [..] N/M: a, b(build)` bar and adds `units` and `running` to each `snapshot build progress` line, clearing them at a `Finished` line.
- Add unit tests for the splitter, the bar parser and the logged fields, and record the measured numbers in `docs/cloud-snapshot-builds.md` and a changelog entry.
