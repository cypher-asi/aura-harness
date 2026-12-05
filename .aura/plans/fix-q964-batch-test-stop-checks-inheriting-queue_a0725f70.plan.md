---
name: 'Fix q964 batch test: stop checks inheriting queue variables'
overview: q964 does not break the test. The test fails whenever it runs inside a merge-queue batch, because the queue's lone-entry checks inherit AURA_QUEUE_BATCH=1 from the queue's own environment. Fix that in the merge queue, merge q964's branch with main, and ship the two together.
created_at: 2026-12-04T07:38:10Z
author: 0e314ff67ca596439b2382eac69f111cec106d77191cd710e95136c9212f7546
model: claude/claude-opus-5-5
machine: aura-rus347-0e31
todos:
- id: check-landed
  content: Confirm q964 has not landed; merge its branch into this branch
  status: pending
- id: fix-env
  content: Clear inherited AURA_QUEUE_BATCH/BASE in checks.rs spawn via a check_command helper
  status: pending
- id: unit-test
  content: Add unit test asserting the queue variables come only from the queue
  status: pending
- id: changelog
  content: Add changelog.d entry for the fix
  status: pending
- id: verify
  content: Run fmt, clippy -D warnings, crate tests, batch test under AURA_QUEUE_BATCH=1, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Fix q964 batch test: stop checks inheriting queue variables

q964 does not break the test. The test fails whenever it runs inside a merge-queue batch, because the queue's lone-entry checks inherit AURA_QUEUE_BATCH=1 from the queue's own environment. Fix that in the merge queue, merge q964's branch with main, and ship the two together.

## Todos

- [ ] Confirm q964 has not landed; merge its branch into this branch
- [ ] Clear inherited AURA_QUEUE_BATCH/BASE in checks.rs spawn via a check_command helper
- [ ] Add unit test asserting the queue variables come only from the queue
- [ ] Add changelog.d entry for the fix
- [ ] Run fmt, clippy -D warnings, crate tests, batch test under AURA_QUEUE_BATCH=1, check_file_size.sh
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## What is actually failing

`batch::a_batchs_checks_run_every_test_and_an_entry_alones_fail_fast` (in `crates/exec/aura-exec-merge-queue/tests/it/batch.rs`) runs a small queue. It expects the first check, on a batch of three, to see `AURA_QUEUE_BATCH=1`. Once the batch is narrowed to one entry, it expects a later check to see the variable unset (`[]`).

`run_check_on` in `crates/exec/aura-exec-merge-queue/src/checks.rs` starts each check with `sh -c` and adds the queue's variables from `check_env`. It never clears the variables it inherits from the parent process. When the real merge queue tests a batch, it runs `cargo test` with `AURA_QUEUE_BATCH=1`, so the inner queue in this test gives every check that variable, lone entries included, and `[]` never shows up. I reproduced this on main:

- `cargo test -p aura-exec-merge-queue --test it batch::a_batchs_checks` passes.
- `AURA_QUEUE_BATCH=1 cargo test ...` fails with `["[1]", "[1]", "[1]", "[1]"]`.

That is why both of q964's batches failed. q964 tested alone will pass. Its branch is not the cause: it doesn't touch the merge queue, and it merges with main without conflicts. The fault is in the product, not the test. A queue whose own process has `AURA_QUEUE_BATCH` or `AURA_QUEUE_BASE` set leaks them into every check, which tells a lone entry's checks to run every test. They should fail fast, and the base could be stale.

## The fix

In `spawn` in `checks.rs`, remove `BASE_ENV` and `BATCH_ENV` from the child's environment before applying `env`. The queue becomes the only source of those two variables. Every caller (`checking.rs`, `diagnose.rs`) already passes them through `check_env`, so nothing depends on inheriting them. I'll move the setup of the `Command` into a small `check_command(dir, command, env)` helper so the fix can be tested without touching the process environment. Changing the process environment in a test is unsafe and would affect other tests running at the same time.

Unit test in the `checks.rs` tests module: `the_queues_variables_come_only_from_the_queue`.

- With an empty `env`, `as_std().get_envs()` lists `AURA_QUEUE_BATCH` and `AURA_QUEUE_BASE` as removed (`None`).
- With `env` holding `AURA_QUEUE_BATCH=1`, it lists `Some("1")`.

This test fails without the fix. The integration test is the end-to-end check: after the fix it must also pass when run with `AURA_QUEUE_BATCH=1`.

## Branch and shipping

I'm already on `aura/fix-q964-s-failing-batch-test-rus347`, cut from the latest main. Before changing anything I'll check whether q964 has landed on main. If it has, I'll stop and report. If not, I'll merge `origin/aura/runner-health-build-and-boot-time-rus339` into this branch (verified with `git merge-tree`: no conflicts), then add the fix and a changelog entry, `repos/aura-harness/changelog.d/fix-q964-s-failing-batch-test-rus347.md`. q964 brings its own entry.

## Checks before shipping

All of these run from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test` for `aura-exec-merge-queue`, plus the crates q964 touches: `aura-engine-cloud`, `aura-app`, `aura-cli`, `aura-node`, `aura-ui-terminal` and `aura-ui`.
- The batch test run five times, both normally and with `AURA_QUEUE_BATCH=1 AURA_QUEUE_BASE=bogus`.
- `bash scripts/check_file_size.sh`

Then `git_ship`, followed by a short report to COO2.
