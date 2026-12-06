---
name: Fix main's cargo fmt check
overview: Move one out-of-order module declaration in aura-ui-terminal's app/mod.rs so `cargo fmt --all -- --check` passes on main again, verify clippy and the crate's tests, and ship through the merge queue.
created_at: 2026-12-05T01:59:30Z
author: 9ab5022fd94891d66d72c95cbb09e3410023c8df01680afaf745ae021becf299
model: claude/claude-opus-5-5
machine: aura-rus432-9ab5
todos:
- id: fmt
  content: Run cargo fmt --all in repos/aura-harness to reorder mod pointer_look after pub mod plans
  status: pending
- id: changelog
  content: Add changelog.d/main-fails-cargo-fmt-check-rus432.md entry
  status: pending
- id: verify
  content: Run fmt --check, clippy and aura-ui-terminal tests
  status: pending
- id: ship
  content: Ship through the merge queue with git_ship and report the culprit landing (q1085) to COO2
  status: pending
---

# Fix main's cargo fmt check

Move one out-of-order module declaration in aura-ui-terminal's app/mod.rs so `cargo fmt --all -- --check` passes on main again, verify clippy and the crate's tests, and ship through the merge queue.

## Todos

- [ ] Run cargo fmt --all in repos/aura-harness to reorder mod pointer_look after pub mod plans
- [ ] Add changelog.d/main-fails-cargo-fmt-check-rus432.md entry
- [ ] Run fmt --check, clippy and aura-ui-terminal tests
- [ ] Ship through the merge queue with git_ship and report the culprit landing (q1085) to COO2

<!-- end of generated header: edit below -->

## What is broken

On main (d36b03cd, which is what this branch is at), `cargo fmt --all -- --check` in `repos/aura-harness` reports exactly one diff: in `crates/ui/aura-ui-terminal/src/app/mod.rs`, `mod pointer_look;` sits before `pub mod plans;`. rustfmt sorts module declarations alphabetically, so it must come after `plans`. No other file is flagged.

## Where it came from

The line was added by commit 1a0baf3e8a ("TO-DO drawer hover asks for a frame when the lit item changes", RUS409). It landed on main in merge 11d5407af6, which is `aura/slow-hover-on-the-task-list-2-rus409` (q1085).

The merge queue let it through because its checks never run rustfmt. `.aura/merge-queue.toml` runs `bash .aura/queue-check.sh build` and `bash .aura/queue-check.sh test` (also the preship check), and `queue-check.sh` only runs cargo build and cargo nextest/test. It has no fmt or clippy step. Only the GitHub workflow (`.github/workflows/ci.yml`) runs `cargo fmt --all -- --check`. This task does not change the queue's checks; that goes in the report.

## The fix

- Run `cargo fmt --all` in `repos/aura-harness` (or move the one line by hand), which swaps the two lines so `pub mod plans;` comes before `mod pointer_look;`.
- Add a changelog entry `repos/aura-harness/changelog.d/main-fails-cargo-fmt-check-rus432.md` saying the module order was fixed so the fmt check passes.

## Checks before shipping

- `cargo fmt --all -- --check` passes in `repos/aura-harness`.
- `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings` passes.
- `cargo test -p aura-ui-terminal` passes.

Then ship with `git_ship`, which merges the latest main first; re-run the fmt check after that pull in case another landing added a new violation.
