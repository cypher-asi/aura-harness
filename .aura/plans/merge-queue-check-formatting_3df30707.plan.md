---
name: 'Merge queue: check formatting'
overview: Add a fail-fast `cargo fmt --all -- --check` step for the harness to `.aura/queue-check.sh`, ahead of any build or test, that names the misformatted files, holds the queue rather than charging the entry when rustfmt is missing, and is covered by tests with real rustfmt.
created_at: 2026-12-05T02:11:00Z
author: b11f3a058e3cc6da88926efe145fa48f9351f7073167714a14f9be12f61aa2cc
model: claude/claude-opus-5-5
machine: aura-rus435-b11f
todos:
- id: script
  content: Add check_format step, AURA_QUEUE_FMT switch and header docs to .aura/queue-check.sh
  status: pending
- id: stub
  content: Extend the stub cargo, env_remove list and run_script helper in tests/it/queue_check/mod.rs
  status: pending
- id: tests
  content: Write tests/it/queue_check/format.rs (real rustfmt pass/fail, target note, 127, skips)
  status: pending
- id: docs
  content: Add 'Formatting first' to merge-queue-runner.md §7 and the changelog fragment
  status: pending
- id: verify
  content: Run queue_check and fragment tests, fmt, clippy, file-size check; try the script by hand
  status: pending
- id: ship
  content: Ship with git_ship
  status: pending
---

# Merge queue: check formatting

Add a fail-fast `cargo fmt --all -- --check` step for the harness to `.aura/queue-check.sh`, ahead of any build or test, that names the misformatted files, holds the queue rather than charging the entry when rustfmt is missing, and is covered by tests with real rustfmt.

## Todos

- [ ] Add check_format step, AURA_QUEUE_FMT switch and header docs to .aura/queue-check.sh
- [ ] Extend the stub cargo, env_remove list and run_script helper in tests/it/queue_check/mod.rs
- [ ] Write tests/it/queue_check/format.rs (real rustfmt pass/fail, target note, 127, skips)
- [ ] Add 'Formatting first' to merge-queue-runner.md §7 and the changelog fragment
- [ ] Run queue_check and fragment tests, fmt, clippy, file-size check; try the script by hand
- [ ] Ship with git_ship

<!-- end of generated header: edit below -->

## How it works today

The queue's build, test and pre-ship checks all run `.aura/queue-check.sh`. That script works out which projects and harness crates an entry changes, then runs `cargo build` and `cargo test`/nextest. Only the GitHub workflow runs `cargo fmt --all -- --check`, so a misformatted `mod` line in `aura-ui-terminal/src/app/mod.rs` landed and broke fmt on main.

When a check fails, the queue's reason is the last 30 lines of the check's log (`checks.rs`, `tail`). Exit 127 counts as runner trouble (`trouble::check_symptom`): the queue holds and does not charge the entry. Queue machines get rustup with the `rustfmt` component (`aura-engine-cloud` `snapshots/mod.rs`), and `rust-toolchain.toml` lists it too. On this machine, `cargo fmt --all -- --check` on the whole harness takes about 8 s.

## The new step in queue-check.sh

A new `check_format` function runs in `repos/aura-harness` before Postgres starts and before any cargo build or test. It runs in both `build` and `test`, because pre-ship runs only `test`. It runs only when the harness is checked with crates picked, so entries that change only docs, plans or changelog fragments skip it. It is also skipped during the queue's diagnosis reruns (when `AURA_QUEUE_TESTS` is set) and when `AURA_QUEUE_FMT=0`, which joins the other switches in the header.

- **rustfmt is missing.** If `cargo fmt --version` fails, the script prints a clear line (rustfmt not installed, `rustup component add rustfmt`, `rust-toolchain.toml` lists it) and exits 127. The queue reads that as runner trouble and holds instead of failing the entry.
- **Running the check.** It runs `cargo fmt --all -- --check`, captures the output and prints the diff. It reads the misformatted files from rustfmt's `Diff in <path>:<line>:` lines, which also covers the older ` at line N` form, and makes them relative to the harness.
- **Whose files fail.** Files the change brings fail the check. These are the harness `.rs` files in the entry's diff, or every file when the script can't tell (no merge, run by hand). The output ends with a short summary that stays inside the queue's 30-line reason: "formatting check failed", up to 20 `repos/aura-harness/<file>` lines, then "run `cargo fmt --all` in repos/aura-harness, commit and ship again". The script exits 1.
- **The target's own files.** Misformatted files the target already has, and the entry doesn't touch, only get a `queue-check: note: fmt: ...` line, which shows in the entry's result. A misformatted main then doesn't fail every unrelated entry, which matches the queue's rule that an entry fails only for what it did.
- **No file named.** If rustfmt fails without naming a file (a parse error), the step adds a note and lets the build decide, because the compiler's message is the clearer one.

The script's header comment describes the step and the new switch.

## Tests

In `repos/aura-harness/tests/it/queue_check/mod.rs`:

- The stub `cargo` gets a `fmt` branch. By default it exits 0 and records nothing, so every existing case keeps its expected calls. With `QUEUE_CHECK_NO_RUSTFMT`, it fails like a cargo without rustfmt. With `QUEUE_CHECK_REAL_FMT`, it drops the stub folder from `PATH` and hands off to the real `cargo fmt`.
- `check_output` moves over a small `run_script` that returns the raw `Output`, so a case can check the exit code.
- `env_remove` gains `AURA_QUEUE_FMT`, `AURA_QUEUE_TESTS`, `AURA_QUEUE_TIP` and the two stub switches.
- The file gets a `mod format;` line and stays under 500 lines.

The new `tests/it/queue_check/format.rs` uses a real one-crate harness (`Cargo.toml`, `src/lib.rs`, the top's `rust-toolchain.toml` copied in). Cases that need the real rustfmt skip with a note when `cargo fmt --version` fails:

- An entry that brings misformatted `src/lib.rs` fails the build check, names `repos/aura-harness/src/lib.rs` in its output, and makes no cargo build call (fail fast).
- An entry that brings clean code passes and builds.
- A target with a misformatted file the entry doesn't touch passes, with a note naming that file. With no merge to compare (can't tell), the same tree fails.
- Without rustfmt (the stub), the check exits 127 and prints the install hint. `AURA_QUEUE_FMT=0`, a diagnosis rerun (`AURA_QUEUE_TESTS`) and a docs-only entry all pass without asking for rustfmt.

## Docs and changelog

A short "Formatting first" subsection goes after "Pre-ship check" in §7 of `repos/aura-harness/docs/merge-queue-runner.md`. It covers what runs and when, the failure message, the target's own misformatted files, the 127 hold, `AURA_QUEUE_FMT=0`, and clippy left out on purpose. Running `cargo clippy --all-targets -- -D warnings` in the queue would add a full extra compile to every run, so it is listed as an option for later and CI keeps that gate. The lease sections (§5, §10), where RUS420 works, are not touched.

The fragment goes in `repos/aura-harness/changelog.d/merge-queue-check-formatting-rus435.md` with a `### ` title and `##### Changed`.

## Verification

From `repos/aura-harness`:

- `cargo test -p aura --test it queue_check::`
- `cargo test -p aura --test it changelog_fragments::`
- `cargo fmt --all -- --check`
- `cargo clippy -p aura --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`

Then run the script once by hand on a scratch misformat to see the real message. Ship with `git_ship`. Because the entry changes `.aura/queue-check.sh`, the queue runs every check on it.
