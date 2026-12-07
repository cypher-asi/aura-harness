---
name: Deterministic processor lock release
overview: The processor lock test is flaky because a flock lock outlives its FileLock whenever another thread is spawning a process at the moment it is dropped. Fix the lock so dropping it always releases it, add a deterministic regression test, and prove it under load.
created_at: 2026-12-06T04:23:27Z
author: 11240a72bdd79c40179069af9c86d75bc3e8b161a26718bff3c4abd6428dc093
model: claude/claude-opus-5-5
machine: aura-rus579-1124
todos:
- id: branch
  content: Start a fresh task branch with git_start_task
  status: pending
- id: repro
  content: Reproduce the flake with a scratch stress test that spawns processes while dropping and retaking the lock
  status: pending
- id: fix
  content: Add FileLock Drop that unlocks explicitly (flock LOCK_UN on Unix, no-op elsewhere) and update docs
  status: pending
- id: test
  content: 'Add a unix regression test: a cloned descriptor must not keep the lock after drop'
  status: pending
- id: verify
  content: Repeat the test hundreds of times and the full crate under load; remove the scratch test
  status: pending
- id: checks
  content: Run fmt check, clippy -D warnings and check_file_size.sh
  status: pending
- id: ship
  content: Write the changelog.d entry and ship through the merge queue
  status: pending
---

# Deterministic processor lock release

The processor lock test is flaky because a flock lock outlives its FileLock whenever another thread is spawning a process at the moment it is dropped. Fix the lock so dropping it always releases it, add a deterministic regression test, and prove it under load.

## Todos

- [ ] Start a fresh task branch with git_start_task
- [ ] Reproduce the flake with a scratch stress test that spawns processes while dropping and retaking the lock
- [ ] Add FileLock Drop that unlocks explicitly (flock LOCK_UN on Unix, no-op elsewhere) and update docs
- [ ] Add a unix regression test: a cloned descriptor must not keep the lock after drop
- [ ] Repeat the test hundreds of times and the full crate under load; remove the scratch test
- [ ] Run fmt check, clippy -D warnings and check_file_size.sh
- [ ] Write the changelog.d entry and ship through the merge queue

<!-- end of generated header: edit below -->

## Why the test is flaky

`ProcessorLock` wraps `FileLock` in `crates/exec/aura-exec-merge-queue/src/lock.rs`. On Unix it takes `flock(LOCK_EX)` on a freshly opened file and relies on closing the file to release it. A flock lock belongs to the open file description, not to the descriptor, and it is only released when the last descriptor referring to that description is closed.

The crate's unit tests run in one multi-threaded binary, and many of them spawn `git` (`git/tests.rs`, `moved_roots/tests.rs`, `stale_locks/tests.rs`, `start_commit/tests.rs`). Spawning a process copies the whole descriptor table into the child until it calls exec; the lock file is `O_CLOEXEC`, so the copy only lives for that short window. If `drop(first)` in `one_processor_holds_the_lock_until_it_drops_it` lands inside that window, the child's copy keeps the description locked, and the next `ProcessorLock::acquire` returns `None`. Run alone, nothing spawns, so it always passes; in a busy full run it fails now and then.

This is a real defect in the lock, not just the test. In production the processor runs in the same process as other queues' processors and checks that spawn `git`, `gh` and `sh`, so a processor that drops its lock can make the next `MergeQueue::processor()` call see the queue as still held and skip it. Mutual exclusion is never broken (the window only makes the lock look held longer), but liveness is, so the fix goes in the lock.

## The fix

`FileLock` gets a `Drop` impl that releases the lock explicitly before the file closes. On Unix that is `flock(LOCK_UN)` through `rustix::fs::flock` with `FlockOperation::Unlock`, which releases the lock on the open file description no matter how many copies of the descriptor exist, so a half-spawned child's copy no longer holds it. On Windows the lock is the no-sharing open, handles are created non-inheritable, and closing is already the release, so its `os::unlock` does nothing; the unsupported-platform stub does nothing too.

- Rename the private `_file` field to `file`, since `Drop` now uses it.
- Add `os::unlock(&File)` next to `os::try_lock` for each platform.
- If the unlock call fails, log it at `debug` with `tracing` and carry on: closing the file still releases the lock once the last copy closes, so there is nothing better to do, and the comment says so.
- Update the module docs of `lock.rs` and the invariant in `store.rs` to say the lock is released when the holder drops it, even while a child process spawned meanwhile still has a copy of the descriptor.

No sleeps and no retries are added; `acquire` stays a single non-blocking try.

## A test that fails without the fix

A new unit test in `lock.rs` models the spawn window deterministically: take the lock, `try_clone()` its file (a duplicate descriptor of the same open file description, exactly what a child holds before exec), drop the `FileLock`, and assert that `FileLock::try_exclusive` succeeds while the clone is still alive. Without the `Drop` impl this fails every time on Unix; with it, it passes every time. It is `#[cfg(unix)]` because the Windows lock has no shared descriptions.

## Proving it

- Before the fix, reproduce the flake with a scratch stress test (not committed): several threads spawn `true` in a loop while the main thread repeats acquire, drop, acquire thousands of times, and confirm it fails. Run the same scratch test after the fix and confirm it passes, then delete it.
- Run `cargo test -p aura-exec-merge-queue --lib store::tests::one_processor_holds_the_lock_until_it_drops_it` in a loop of a few hundred runs, and the full crate (`cargo test -p aura-exec-merge-queue`) many times with a high `--test-threads` while other CPU load runs in parallel.
- Run `cargo fmt --all -- --check`, `cargo clippy -p aura-exec-merge-queue --all-targets -- -D warnings` and `bash scripts/check_file_size.sh` from `repos/aura-harness`.

## Shipping

Start a fresh branch with `git_start_task`, write `repos/aura-harness/changelog.d/<branch suffix>.md` with a Fixed entry, and ship with `git_ship`, fixing and reshipping on the same branch if the queue rejects it.
