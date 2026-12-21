---
name: Queue blames main only on proof
overview: The merge queue's diagnosis says the target is broken only when its rerun on the target shows one of the entry's failing tests failing there. Any other rerun failure is reported for what it was and keeps its output. The rerun also starts from a clean tree.
created_at: 2026-12-21T01:34:44Z
author: eb0fc4c45357227f92621c984ec5630a2dc4ecd335df947dd0b4f66a3fd8a568
model: claude/claude-opus-5-5
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-18
todos:
- id: verdict
  content: Add diagnose/on_target.rs with the rerun verdict and unit tests
  status: pending
- id: wire
  content: Use the verdict in rerun_on_target; keep the rerun output; git clean after checkout (diagnose + settle)
  status: pending
- id: it
  content: Integration tests in tests/it/unproven_target.rs
  status: pending
- id: ship
  content: fmt, clippy, tests, changelog fragment, git_ship
  status: pending
---

# Queue blames main only on proof

The merge queue's diagnosis says the target is broken only when its rerun on the target shows one of the entry's failing tests failing there. Any other rerun failure is reported for what it was and keeps its output. The rerun also starts from a clean tree.

## Todos

- [ ] Add diagnose/on_target.rs with the rerun verdict and unit tests
- [ ] Use the verdict in rerun_on_target; keep the rerun output; git clean after checkout (diagnose + settle)
- [ ] Integration tests in tests/it/unproven_target.rs
- [ ] fmt, clippy, tests, changelog fragment, git_ship

<!-- end of generated header: edit below -->

## Where it goes wrong

`rerun_on_target` in `repos/aura-harness/crates/exec/aura-exec-merge-queue/src/integrate/diagnose.rs` treats any non-zero exit of the rerun on the target as "the target fails these tests on its own" and parks the entries (`HoldKind::TargetBroken`). A rerun cut off for silence or time, one that fails to build, or one that fails other tests all read as a broken target. The rerun's log is read only for an excerpt of the named tests, so when none of them failed nothing is kept. Also, `git checkout --detach --force <target>` leaves untracked files in the worktree.

Main at 48b1967c passes the changelog check on a clean checkout. Run outside the queue, the check is clean for all five projects. So r154 and r156 were false alarms.

## Change

- Add `integrate/diagnose/on_target.rs`. It holds a pure function that reads the rerun's result and its log and returns one of three verdicts. `Passed` means the entry broke the tests. `Confirmed(tests)` means the log shows tests that failed on the merge failing again here. `Unproven(why)` means the rerun timed out, went silent, couldn't start, failed to build, failed only other tests, or exited non-zero without failing any of them.
- `rerun_on_target` holds for a broken target only on `Confirmed`. The hold names only the confirmed tests and quotes their output, or else the end of the log. `known_broken` is set only then.
- On `Unproven`, the entry's own failure stands. For a batch, it is narrowed down as with any failed batch. Nothing is parked and nothing says the target is broken. The reason says the rerun on the target could not show the target broken, and why. The excerpt ends with the end of the rerun's log, so the run record's `output` (the tail of the excerpt) keeps it.
- After the checkout of the target, run `git clean -fd` in the diagnosis rerun and in `trouble/settle.rs`'s plain-target rerun, so untracked files left behind can't change the result.

## Tests

- Unit tests in `on_target.rs` cover the verdicts: a pass; a confirmed test; a timeout; a silence cut-off; a build error with no test lines; other tests failing; and libtest and nextest output.
- Integration tests in a new `tests/it/unproven_target.rs`, driven by a fake cargo that behaves differently on main, cover four cases. A rerun that fails without the test fails the entry, holds nothing, and keeps the rerun's output in the run record. A rerun that hits a build error does the same. A stray untracked file in the worktree doesn't fail main. A real broken main is still held, which the existing `broken_target.rs` tests cover.

## Decisions

- An unproven rerun fails the entry rather than holding the runner. The entry's tests failed twice on its merge, and a runner hold would stop the whole queue. This is how the queue behaved before the diagnosis existed.
- Use `git clean -fd` without `-x`, so ignored build output stays and the rerun isn't slowed down.
