---
name: Split the three over-limit files and gate the merge queue on file size
overview: Bring hub/mod.rs, runner.rs and recover/state.rs under 500 lines by moving code into submodules, with no logic changes. Then add the file-size check to .aura/queue-check.sh so the queue refuses entries that push a file over the limit.
created_at: 2026-12-05T04:32:01Z
author: a865e997691072cdba762fdb004f8294a7a245ad84b9675508a734c2eb4e348b
model: claude/claude-opus-5-5
machine: aura-rus450-a865
todos:
- id: queue-size-check
  content: Add check_size to .aura/queue-check.sh (fail on files the change brings, note others), document it, update README
  status: pending
- id: split-hub
  content: Move saved placements from hub/mod.rs into hub/saved.rs with re-exports
  status: pending
- id: split-runner
  content: Move runner.rs wire types to runner/wire.rs and RunnerApi + impl to runner/api.rs
  status: pending
- id: split-state
  content: After RUS446 answers (or no conflict), move Hold to state/hold.rs, wave methods to state/wave.rs, reset_in to state/reset.rs
  status: pending
- id: verify
  content: fmt, clippy -D warnings and tests for the three crates; size check passes; exercise check_size by hand
  status: pending
- id: changelog-ship
  content: Write the changelog fragment, run the fragment test, git_ship, report to COO2
  status: pending
---

# Split the three over-limit files and gate the merge queue on file size

Bring hub/mod.rs, runner.rs and recover/state.rs under 500 lines by moving code into submodules, with no logic changes. Then add the file-size check to .aura/queue-check.sh so the queue refuses entries that push a file over the limit.

## Todos

- [ ] Add check_size to .aura/queue-check.sh (fail on files the change brings, note others), document it, update README
- [ ] Move saved placements from hub/mod.rs into hub/saved.rs with re-exports
- [ ] Move runner.rs wire types to runner/wire.rs and RunnerApi + impl to runner/api.rs
- [ ] After RUS446 answers (or no conflict), move Hold to state/hold.rs, wave methods to state/wave.rs, reset_in to state/reset.rs
- [ ] fmt, clippy -D warnings and tests for the three crates; size check passes; exercise check_size by hand
- [ ] Write the changelog fragment, run the fragment test, git_ship, report to COO2

<!-- end of generated header: edit below -->

## Why main is over the limit

`bash repos/aura-harness/scripts/check_file_size.sh` fails on three files. The merge queue let this happen for two reasons:

- **The queue never runs the size check.** `.aura/queue-check.sh` runs `cargo fmt --check`, then build and test. The size check runs only in CI's Invariants workflow, and the queue doesn't wait for CI. `runner.rs` went from 479 to 511 lines through the queue, in q1121 (`aura/preship-on-cloud-runner-n3o1`).
- **One commit skipped the queue.** `3353ca9995` ("The coordinator fixes members stuck waiting for sign-in"), by n3o, was pushed straight to main. It took `hub/mod.rs` to 501 lines and `recover/state.rs` to 684. A queue check can't catch a direct push. Report this to COO2; don't try to fix it.

## The splits (moves only)

Each crate already uses `foo.rs` with a `foo/` folder for submodules, so new files go in the existing folders. Items keep their public paths through re-exports, and their callers stay unchanged. Visibility changes only where a moved item must stay reachable from its old module (`pub(super)`). Doc links that pointed at items now in another file get explicit paths, such as `(super::RunnerApi::drain)`, so rustdoc still resolves them.

**`crates/engine/aura-engine-cloud/src/hub/mod.rs` (501 lines).** Move `SavedPlacement`, `saved_placements` and `saved_cloud_agents` into a new `hub/saved.rs`. They read saved placements without a running hub. Add `mod saved;` and `pub use self::saved::{saved_cloud_agents, saved_placements, SavedPlacement};`. `load_placements`, `PlacedAgent` and `PlacementFile` stay in `mod.rs`: other hub modules use their private fields. `saved.rs` is a child module, so it can still read `PlacementFile.agents`. That leaves about 455 lines.

**`crates/exec/aura-exec-merge-queue/src/runner.rs` (511 lines).** Split it two ways:
- `runner/wire.rs` gets the wire types: `RunnerSpec`, `RunnerPage`, `DrainRequest`, `EnqueueRequest` with its `From`, `EnqueueAnswer` with its `From<&Enqueued>`, `FilesRecord`, `Handoff`, `RunnerError`, `ActRequest` and `ActAnswer`.
- `runner/api.rs` gets the `RunnerApi` trait with its default methods, plus `impl RunnerApi for QueueRunner`. It reads `RELEASE_PAGE` and `QueueRunner`'s private fields through `super`, which a child module may do.
- `runner.rs` keeps the module docs, constants, the `QueueRunner` struct and its inherent impl, and adds `pub use wire::{...}; pub use api::RunnerApi;`. Remove imports that no longer have a use, such as `MergeEntry`, `EntryId`, `Enqueued` and serde. That leaves about 240 lines.

**`crates/surface/aura-app/src/event_loop/recover/state.rs` (684 lines).** Split it three ways:
- `state/hold.rs` gets the `Hold` enum and its impl. `is_due`, `probe_due` and `due_at` become `pub(super)` so `take_wave` can still call them. `state.rs` re-exports it with `pub(crate) use hold::Hold;`.
- `state/wave.rs` gets a second `impl Recovery` block with the pacing methods: `paced`, `set_wave`, `wave`, `take_due` (`#[cfg(test)]`), `take_wave`, `wave_after`, `wave_due` and `take_wave_due`. It reaches `self.state()`, `RELEASE_WAVE` and the private fields through `super`.
- `state/reset.rs` gets `reset_in` and `unit_ms`, using `super::MINUTE_MS`. `state.rs` re-exports it with `pub(crate) use reset::reset_in;`.
- `state.rs` keeps the docs, constants, `retry_wait`, `backoff`, `Recovery`, `State`, the hold and clear methods, and `wait_on`, `clear_sign_ins` and `clear_plan_limits`. That leaves about 450 lines.

`recover/mod.rs` keeps working without edits: `state::Hold`, `state::{reset_in, Recovery}` and `state::RELEASE_GAP` all still resolve. `state/tests.rs` uses `use super::*`, which also picks up the `pub(crate) use` re-exports.

**Coordination.** RUS446 has been asked whether it is editing `recover/` (message sent while planning). Move `state.rs` last. If RUS446 says it is changing `state.rs`, take its changes first or keep the move clear of them. If it hasn't answered by then, go ahead: the move is mechanical, and a later conflict is easy to resolve. Neither main nor any remote branch has RUS446 changes to that file.

## Gating the queue on file size

Add a size check to `.aura/queue-check.sh`, modeled on the format check:

- Add `SIZE_CHECK=repos/aura-harness/scripts/check_file_size.sh` and a variable `size_files`. It holds the files the change brings, relative to the top (`$files`), or `all` when `changed_files` can't tell.
- `needs_size_check` runs the check for both `build` and `test`, so the pre-ship check, which runs `test` only, gets it too. Skip it when `AURA_QUEUE_SIZE=0` or when the queue's diagnosis reruns named tests (`AURA_QUEUE_TESTS`).
- `check_size` runs the script and returns 0 when it passes. Otherwise it reads the over-limit files from the `::error file=<path>::` lines.
  - It fails when one of those files is among the files the change brings, or when `size_files` is `all`. The last lines name each file and its line count, and say to split it into submodules and ship again, because the queue quotes them.
  - Files the target already has over the limit are a `queue-check: note:`, so one bad file on main doesn't fail every unrelated entry. Any change that grows a file past 500 lines touches that file, so the change that pushes it over fails.
  - If the script fails without naming a file, print its output and continue with a note, as the format check does.
- Call it right after the format check, before Postgres and the build, since it takes about a second.
- Document it in the header comment next to the formatting paragraph and the switches line. Update `README.md` line 26 to say the queue also runs the 500-line size check.

`.aura/queue-check.sh` is in `TOP_EVERY`, so this entry runs every check in the queue: that is expected.

## Verifying and shipping

The branch `aura/split-files-over-the-500-line-limit-rus450` is already fresh off `origin/main`.

- From `repos/aura-harness`, run `cargo fmt --all`, then `cargo clippy -p aura-engine-cloud -p aura-exec-merge-queue -p aura-app --all-targets -- -D warnings`, then `cargo test -p aura-engine-cloud -p aura-exec-merge-queue -p aura-app`. Fix only what the move caused, such as unused imports and doc links.
- Run `bash repos/aura-harness/scripts/check_file_size.sh`. It should print "file size check passed".
- Test `check_size` by hand with `bash -n`, and `shellcheck` if it's installed. Run the function, extracted with `sed`, against a scratch commit that pads one `.rs` file past 500 lines. Check that it fails when that file is in `size_files`, notes it when it isn't, and passes on the clean tree.
- Write `repos/aura-harness/changelog.d/split-files-over-the-500-line-limit-rus450.md`. Use a `###` title and a `##### Changed` note: the queue now fails an entry that pushes a Rust file over 500 lines, and three files were split. Run `cargo test -p aura --test it changelog_fragments::`.
- Ship with `git_ship`.

## Decisions

- The size check fails only on over-limit files the change brings, not on every file over the limit. That matches the format check and keeps one bad file on main from blocking the queue. It still stops every queued change from pushing a file over.
- `retry_wait` and `backoff` stay in `state.rs` beside the retry methods that use them, so fewer items change visibility.
- The direct push to main (`3353ca9995`) is reported to COO2, not fixed here. Branch protection on main is the user's call.
