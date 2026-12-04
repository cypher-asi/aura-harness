---
name: Clear stale git locks after a runner crash
overview: At start, and after a stall cut-off, the merge-queue processor removes git `*.lock` files a dead run left in its repo, but only when no git process is running in that repo. A crash in the middle of a fetch then costs only the crash's attempt, and the entry still lands.
created_at: 2026-12-04T05:23:54Z
author: bc2d7025a98cc18fd572234bb7eec172e94ef17e7d2a417b21f556a7bb1ec0e4
model: claude/claude-opus-5-5
machine: aura-rus319-bc2d
todos:
- id: base
  content: git_start_task; merge RUS313's item-3 branch if not yet on main
  status: pending
- id: module
  content: 'Add src/stale_locks.rs: scopes, candidate listing, /proc git check, guarded removal'
  status: pending
- id: wire
  content: Integrator::clear_stale_locks, GitIntegrator scope + owns_clone, call in Processor::recover, runner start owns clone
  status: pending
- id: abort
  content: 'Add #[doc(hidden)] QueueRunner::abort for crash tests'
  status: pending
- id: unit-tests
  content: 'Unit tests: scopes, changed-lock guard, live git blocks, process filter'
  status: pending
- id: it-test
  content: 'tests/it/runner_crash.rs: kill mid-fetch, new runner lands with attempts 2; verify it fails without the fix'
  status: pending
- id: docs
  content: Roadmap 3.3 + Decisions, runner.md failure row, changelog fragment
  status: pending
- id: ship
  content: fmt, clippy, tests, file-size check; git_ship and report to COO2
  status: pending
---

# Clear stale git locks after a runner crash

At start, and after a stall cut-off, the merge-queue processor removes git `*.lock` files a dead run left in its repo, but only when no git process is running in that repo. A crash in the middle of a fetch then costs only the crash's attempt, and the entry still lands.

## Todos

- [ ] git_start_task; merge RUS313's item-3 branch if not yet on main
- [ ] Add src/stale_locks.rs: scopes, candidate listing, /proc git check, guarded removal
- [ ] Integrator::clear_stale_locks, GitIntegrator scope + owns_clone, call in Processor::recover, runner start owns clone
- [ ] Add #[doc(hidden)] QueueRunner::abort for crash tests
- [ ] Unit tests: scopes, changed-lock guard, live git blocks, process filter
- [ ] tests/it/runner_crash.rs: kill mid-fetch, new runner lands with attempts 2; verify it fails without the fix
- [ ] Roadmap 3.3 + Decisions, runner.md failure row, changelog fragment
- [ ] fmt, clippy, tests, file-size check; git_ship and report to COO2

<!-- end of generated header: edit below -->

## Why runs trip over locks today

Git writes a `<file>.lock` next to each ref, index or config it changes. It renames or removes the lock when it finishes. It also removes it on SIGTERM or SIGINT, but it can't on SIGKILL. The queue runs every git call with `kill_on_drop` (`src/git.rs`), so a run that is dropped (an abort, a stall cut-off, or a planned stop past item 3's 20 s grace) leaves its locks behind. So does a node that is SIGKILLed or crashes. The next run's `fetch` then fails with "cannot lock ref 'refs/aura-queue/entry'". `Stop::from` (`integrate.rs`) treats that as an ordinary error and fails the entry. A stale `refs/aura-queue/lease-seen.lock` stops the runner from taking its landing lease.

RUS313's item 3 (`aura/planned-stops-don-t-use-up-attempts-2-rus313`) is still in the queue and changes the same supervisor code. The build starts on top of it. If it has not reached `origin/main` by then, merge that branch into ours first, and pull main again before shipping.

## The cleanup rule

A new module, `src/stale_locks.rs`, holds the rule. Its tests go in `src/stale_locks/tests.rs`, and the Linux process scan can go in `src/stale_locks/procs.rs` if the file grows. The rule:

- **When.** The cleanup runs in `Processor::recover`, before the queue file is touched. `recover` runs at every processor start (`supervise.rs` `run_loop`, before the landing lease is waited for) and after a stall cut-off (`after_step`). Those are exactly "at start" and "before it retries an entry that was interrupted".
- **Only with no git process in the repo.** A process counts if its `/proc/<pid>/comm` starts with `git` (this covers `git`, `git-remote-http` and a daemonized `gc`), it is not a zombie (the state in `/proc/<pid>/stat`), and its `/proc/<pid>/cwd` lies under the repo's top, its common git dir or the queue's work folder (all canonicalized). Processes whose cwd can't be read belong to another user or are already gone, so they are skipped. The check also catches git orphaned by a crashed parent, which an in-memory counter would miss. The cleanup polls every 200 ms for up to `CLEAR_WAIT` (20 s). If git is still running after that, it logs a warning with the pid and leaves every lock in place, which is today's behaviour.
- **No race with git that starts later.** The cleanup lists the candidate lock files (path, inode, mtime) first, then scans the processes, and then removes only candidates whose inode and mtime haven't changed. Any lock created after the listing is never touched.
- **Which files.** The scope depends on who owns the repo, set by a new `LockScope`:
  - `QueueOwned` is the default, used by the app's local queue on the user's own repo. It covers `*.lock` under `<common>/refs/aura-queue/`, `<common>/logs/refs/aura-queue/`, and the queue worktree's admin dir. That dir is read from `<worktree>/.git` (`gitdir: ...`) and accepted only when it lies inside `<common>/worktrees/`.
  - `WholeClone` is the runner's, which owns its clone. It also covers the `*.lock` files at the top level of `<common>` (index, HEAD, config, packed-refs, shallow and so on), and everything under `refs/`, `logs/`, `worktrees/`, `objects/info/` and `objects/pack/` (not recursive). `<common>/aura/` is never touched, because it holds the queue's own flock files, and deleting a held flock file would break mutual exclusion.
  - The walk never follows symlinks.
- **Other platforms.** On anything other than Linux, the cleanup reports `Unsupported`, logs at debug level and removes nothing, because the process check can't be made there. That covers the app on macOS and Windows; the runner is Linux.

The API, all `pub(crate)`:

```rust
pub(crate) enum LockScope { QueueOwned, WholeClone }
pub(crate) enum Cleanup { Cleared(Vec<PathBuf>), Busy { pid: u32 }, Unsupported }
pub(crate) async fn clear(repo: &RepoPaths, scope: LockScope, wait: Duration) -> Cleanup
```

The blocking file and `/proc` work runs in `spawn_blocking`. Removal errors other than NotFound are logged at warn level per file, and the cleanup moves on to the next one.

## Wiring it in

- `integrate.rs`: add `async fn clear_stale_locks(&self) {}` to the `Integrator` trait as a no-op default, so fakes in tests are unaffected.
- `GitIntegrator`: add a `scope: LockScope` field, `QueueOwned` by default, and a builder `owns_clone(self) -> Self` that sets `WholeClone`. Its trait impl calls `stale_locks::clear(&self.repo, self.scope, CLEAR_WAIT)`, then logs the removed paths at info level, or a warning when git is busy.
- `runner/start.rs`: call `.owns_clone()` on the runner's integrator. `aura-app`'s `factory/service/open.rs` stays as it is (`QueueOwned`).
- `processor.rs` `Processor::recover`: call `self.queue.inner.integrator.clear_stale_locks().await` first. Add one line to the module's recovery invariant. Keep the file under 500 lines.
- `lib.rs`: add `mod stale_locks;` and one bullet to the crate's module list.
- `runner.rs`: add `#[doc(hidden)] pub async fn abort(&self)`. It takes the task and aborts it without cancelling, as a crash or kill would: nothing is put back, and git under way is killed. It exists for the crash test. Follow the repo rule: test helpers are compiled in and marked `#[doc(hidden)]`, never put behind a feature.

No new dependencies are needed (std only), so there is no hakari change.

## Tests

The unit tests go in `src/stale_locks/tests.rs`:

- With a fake common-dir layout in a tempdir, `QueueOwned` removes `refs/aura-queue/entry.lock` and the worktree admin's `index.lock`. It keeps `refs/heads/main.lock`, `index.lock` and `aura/merge-queue.lock`.
- With the same layout, `WholeClone` removes those as well, but still keeps `aura/merge-queue.lock` and non-lock files.
- A candidate whose mtime changed after the listing is kept.
- On Linux with git available, a live `git hash-object --stdin` (stdin held open, cwd in the repo) makes `clear` with a zero wait return `Busy` and keep the lock. Once it ends, the lock is cleared.
- A table test covers the pure process filter (comm, state, cwd, roots).

The integration test is `tests/it/runner_crash.rs`, under `#[cfg(target_os = "linux")]`, with a `mod runner_crash;` line in `tests/it/main.rs`. It reuses `start`/`wait_for` from `tests/it/runner.rs` by making them `pub(crate)`, or keeps small local copies.

1. Install a `reference-transaction` hook in `world.hub`. While an `armed` file exists and the state is `prepared` with a line ending in ` refs/aura-queue/entry`, the hook touches `reached` and then waits for `release`. The wait is bounded at about 20 s, so the orphaned hook always ends.
2. Start a runner, enqueue `aura/a`, wait for `reached`, then call `runner.abort()`. This kills git in the middle of the fetch, with the ref lock held.
3. Assert that `hub/.git/refs/aura-queue/entry.lock` exists. Remove `armed`.
4. Start a new runner on the same spec and disk. The entry lands with `attempts == 2`, meaning the crash's one plus the landing run's. Assert that the lock is gone and that main moved exactly once. Write `release` at the end.

Before finishing, check that this test fails when the `clear_stale_locks` call is stubbed out: the retry should fail with "cannot lock ref".

## Docs and changelog

- `docs/merge-queue-roadmap.md`: add a short paragraph at the end of section 3.3 saying that crash-left locks are now cleared. In section 6 Decisions, add bullets for the rule: when it runs, the no-git-process condition with its 20 s wait, the inode and mtime guard, the two scopes and why the app's is narrower, Linux only, and never `<common>/aura/`.
- `docs/merge-queue-runner.md`: add a row to the failure table after "Runner crashes mid-check": "Runner crashed or killed mid-git (fetch, merge, landing): git's lock files stay behind" and how the processor clears them.
- `repos/aura-harness/changelog.d/<branch's last segment>.md` gets a `##### Fixed` entry.

## Shipping

Run these in `repos/aura-harness`, then call `git_ship`:

- `cargo fmt --all`
- `cargo clippy -p aura-exec-merge-queue --all-targets -- -D warnings`
- `cargo test -p aura-exec-merge-queue`
- `bash scripts/check_file_size.sh`
