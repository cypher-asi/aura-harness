---
name: Fix check_invariants.sh sh band on main
overview: Move the inline tests of queue_runner/boot.rs into a tests file, so the §1 `Command::new("sh")` band skips them the way it skips every other test file. The runtime code and the band's allowlist stay as they are.
created_at: 2026-12-04T06:53:25Z
author: f9d4e1833cfca87ee6e9b94024952092db81aa6e0a82a9393276bced8ec18cd4
model: claude/claude-opus-5-5
machine: aura-rus345-f9d4
todos:
- id: branch
  content: git_start_task for the fix (fresh branch off main)
  status: pending
- id: move-tests
  content: Move boot.rs inline tests to queue_runner/boot/tests.rs; boot.rs gets `#[cfg(test)] mod tests;`
  status: pending
- id: doc
  content: Add the test-file note after the Subprocess surfaces table in docs/invariants.md
  status: pending
- id: changelog
  content: Add changelog.d fragment in repos/aura-harness
  status: pending
- id: verify
  content: Run check_invariants.sh, fmt, clippy -D warnings, file-size check, aura-engine-cloud tests
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Fix check_invariants.sh sh band on main

Move the inline tests of queue_runner/boot.rs into a tests file, so the §1 `Command::new("sh")` band skips them the way it skips every other test file. The runtime code and the band's allowlist stay as they are.

## Todos

- [ ] git_start_task for the fix (fresh branch off main)
- [ ] Move boot.rs inline tests to queue_runner/boot/tests.rs; boot.rs gets `#[cfg(test)] mod tests;`
- [ ] Add the test-file note after the Subprocess surfaces table in docs/invariants.md
- [ ] Add changelog.d fragment in repos/aura-harness
- [ ] Run check_invariants.sh, fmt, clippy -D warnings, file-size check, aura-engine-cloud tests
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## What fails and why

`bash scripts/check_invariants.sh` in `repos/aura-harness` fails on main with two §1 violations ("Command::new(\"sh\") outside the declared command runners"). Both are in `crates/engine/aura-engine-cloud/src/queue_runner/boot.rs`, at lines 141 and 179. Both lines are inside the file's inline `#[cfg(test)] mod tests`, not in runtime code:

- `the_node_is_started_and_stopped_through_its_unit_when_it_has_one` runs `sh -n -c` to syntax-check `START_NODE`, `STOP_NODE` and `install_unit_script()`.
- `the_script_fills_in_the_user_and_home` runs the install script under `sh -c` with fake `sudo` and `systemctl` on `PATH`.

The runtime part of `boot.rs` only builds strings: the unit text and the install script, which the hub sends to the runner machine through its usual remote exec. It spawns no process on the machine running it. So the invariant (a local `sh -c` runs only where running a command is the point) is not broken in substance. The band misses this only because it tells tests apart by file path (`.*/tests/`, `.*test.*\.rs`, `.*tests.*\.rs`), and an inline test module in a runtime file doesn't match any of them.

## Decision: move the tests, keep the allowlist

The fix moves the test module into its own file, following the repo's convention. The band's allowlist does not change. Adding `queue_runner/boot.rs` to the allowlist would wrongly let a future runtime `sh -c` in that file through, and that weakens the invariant. Moving the tests keeps the band exactly as tight as it is, and it matches how every other `sh` test in this crate already lives (`hub/tests/`, `disk/cleanup/tests.rs`, `snapshots/refused_tests.rs`).

`queue_runner/` uses the non-`mod.rs` layout (`bench.rs` next to `bench/tests.rs`), so the change is:

- Create `crates/engine/aura-engine-cloud/src/queue_runner/boot/tests.rs` with the current test module body, unchanged: `use super::*;` and the four tests.
- In `boot.rs`, replace the inline module with `#[cfg(test)] mod tests;`.

Nothing that `boot` does on the runner changes: `NODE_UNIT`, `install_unit_script()` and the constants stay byte for byte the same.

## Recording the choice

Add a short paragraph to `docs/invariants.md` right after the "Subprocess surfaces" table, before the `## 2.` section. It should say that the `git`, `gh` and `sh` bands skip test files by path (`tests.rs`, `*_tests.rs`, `tests/`), and that an inline `#[cfg(test)] mod tests` in a runtime file is not skipped. Tests that spawn these programs therefore go in a tests file next to the module, as `queue_runner/boot/tests.rs` does, rather than adding the runtime file to an allowlist.

Add the changelog fragment `repos/aura-harness/changelog.d/fix-check-invariants-sh-failure-on-main-rus345.md` with a `### ` title and a `##### Fixed` note: the invariant check passes on main again, and the runner boot tests moved into a tests file.

## Verification

Run each of these from `repos/aura-harness`:

- `bash scripts/check_invariants.sh` should print "Invariant band check passed."
- `cargo fmt --all -- --check`
- `cargo clippy -p aura-engine-cloud --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`
- `cargo test -p aura-engine-cloud --lib queue_runner::boot`, followed by the crate's full `cargo test -p aura-engine-cloud`

Then ship through the merge queue with `git_ship`.
