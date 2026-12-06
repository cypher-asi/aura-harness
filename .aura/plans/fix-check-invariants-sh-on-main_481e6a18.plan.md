---
name: Fix check_invariants.sh on main
overview: 'Make `repos/aura-harness/scripts/check_invariants.sh` pass on main. It currently reports six violations in three files: keyring worker `.complete(` (a name clash), aura-desktop relay `sh` (test only) and the merge queue''s new start commit `git` (production code outside the declared git.rs). Then report why CI let them through.'
created_at: 2026-12-06T02:47:46Z
author: 5ed7cc8453c990e34b7ae4e60132fc1bbc24d49de3cf9cd360a3cb7a57e3d63e
model: claude/claude-opus-5-5
machine: aura-rus551-5ed7
todos:
- id: branch
  content: git_start_task and re-run check_invariants.sh on latest main
  status: pending
- id: keyring
  content: Allowlist os_keyring/worker.rs in the §1/§3 band with reason, script + invariants.md
  status: pending
- id: relay
  content: Move relay.rs inline tests to supervise/unix/relay/tests.rs
  status: pending
- id: startcommit
  content: Add std_command/ok_blocking to merge-queue git.rs; route start_commit_blocking through it; move its tests to start_commit/tests.rs
  status: pending
- id: docs
  content: Update git.rs row in invariants.md and the git band comment in the script
  status: pending
- id: verify
  content: Run check_invariants, fmt, file size, clippy and tests of touched crates and start_commit callers
  status: pending
- id: ship
  content: Add changelog.d entry and git_ship; report to COO2 with CI findings
  status: pending
---

# Fix check_invariants.sh on main

Make `repos/aura-harness/scripts/check_invariants.sh` pass on main. It currently reports six violations in three files: keyring worker `.complete(` (a name clash), aura-desktop relay `sh` (test only) and the merge queue's new start commit `git` (production code outside the declared git.rs). Then report why CI let them through.

## Todos

- [ ] git_start_task and re-run check_invariants.sh on latest main
- [ ] Allowlist os_keyring/worker.rs in the §1/§3 band with reason, script + invariants.md
- [ ] Move relay.rs inline tests to supervise/unix/relay/tests.rs
- [ ] Add std_command/ok_blocking to merge-queue git.rs; route start_commit_blocking through it; move its tests to start_commit/tests.rs
- [ ] Update git.rs row in invariants.md and the git band comment in the script
- [ ] Run check_invariants, fmt, file size, clippy and tests of touched crates and start_commit callers
- [ ] Add changelog.d entry and git_ship; report to COO2 with CI findings

<!-- end of generated header: edit below -->

## What fails today

Running `bash scripts/check_invariants.sh` from `repos/aura-harness` on main (8f25f76640) reports six violations in three files. RUS528 saw two of them. The third file, `start_commit.rs`, landed after their report, in a0fda48233 "Merge queue: create main on an empty repo from the first entry".

| File | Band | What it is | Verdict |
|---|---|---|---|
| `crates/auth/aura-auth/src/vault/os_keyring/worker.rs:114,117` | §1/§3 `.complete(` | `reply.complete(answer)` is `Reply::complete` in `os_keyring/reply.rs`, the keyring thread handing its answer to waiting callers. It is not `ModelProvider::complete`, and aura-auth does not depend on aura-model. | Code is right; the band matches by method name only. |
| `crates/surface/aura-desktop/src/supervise/unix/relay.rs:115` | §1 `Command::new("sh")` | It sits inside the file's inline `#[cfg(test)] mod tests`: a test child that writes 8 MiB through the relay. | Code is right; the band tells tests apart by path only. |
| `crates/exec/aura-exec-merge-queue/src/start_commit.rs:87` | §1 `Command::new("git")` | Production code: `blocking_git` runs `mktree` and `commit-tree` with its own `std::process::Command`, so it skips `git.rs`, the queue's declared exception with its `ALLOWED_SUBCOMMANDS` list. | Real gap: the git spawn is outside the declared site. Fix the code. |
| `start_commit.rs:114,123` | same | Test helpers in the inline test module. | Test only. |

**The keyring fix still holds.** Every backend call runs on the `aura-keyring` thread (`worker.rs` `run`). Callers wait in `Reply::wait`, which uses `block_in_place` on a multi-thread runtime, with a deadline. Jobs whose caller has given up are skipped. Nothing below changes that code. I check it again by running the aura-auth tests.

## Fixes

**Keyring worker: declare an allowed exception, as COO2 asked.** Add `crates/auth/aura-auth/src/vault/os_keyring/worker\.rs` to the §1/§3 allowlist regex in `scripts/check_invariants.sh`. Add a comment bullet giving the reason: `Reply::complete` hands a keyring answer to its waiters, and aura-auth has no aura-model dependency, so it cannot reach a provider. Only this one file is exempt, not the whole crate. In `docs/invariants.md` §1, next to the "Two app call sites are declared too" list, add a short paragraph with the same reason. The other option was renaming `Reply::complete`. I'm not doing that, because the brief asked for a declared exception when the code is correct. A rename can follow later if the team would rather keep the allowlist shorter.

**Relay: move its tests into a tests file.** `docs/invariants.md` already sets this rule (the paragraph after the Subprocess surfaces table): tests that spawn `git`, `gh` or `sh` go in a tests file, and the runtime file is not added to an allowlist. This also follows the earlier `queue_runner/boot.rs` fix. Steps:
- Move the body of the inline module, unchanged, into a new file `crates/surface/aura-desktop/src/supervise/unix/relay/tests.rs`.
- Put `#[cfg(test)] mod tests;` in its place in `relay.rs`. That file uses the non-`mod.rs` layout, so the module resolves to `relay/tests.rs`.

**Start commit: send its blocking git through `git.rs`.** In `crates/exec/aura-exec-merge-queue/src/git.rs`:
- Split the current `git_command` into a `std_command(dir, args, options) -> std::process::Command` builder. That builder is the one place `Command::new("git")` appears. It applies the same `-c` settings, environment variables, no prompt and empty askpass as before.
- `git_command` becomes `tokio::process::Command::from(std_command(..))` with `kill_on_drop(true)`.
- Move the `ALLOWED_SUBCOMMANDS` check into a small `allowed(args)` helper, used by both `run_with` and the new blocking function.
- Add `pub(crate) fn ok_blocking(dir, args, env) -> Result<String, QueueError>`. It runs `std_command(..).output()` and returns the trimmed stdout, or `QueueError::Git` with the stderr (or the stdout when stderr is empty), the same as `ok_with`.
- Like the old `blocking_git`, it has no timeout. Its doc comment says it is only for local plumbing with empty stdin (`mktree`, `commit-tree`).

In `start_commit.rs`:
- Delete `blocking_git` and the `std::process` import.
- `start_commit_blocking` calls `git::ok_blocking(dir, &["mktree"], &[])`, then `git::ok_blocking(dir, &commit_args(&tree), &env())`.
- Move the inline tests unchanged into `src/start_commit/tests.rs`, adding `use std::process::Command;`. The existing test `the_start_commit_has_one_id_in_every_repo_and_writes_no_ref` checks that the async and blocking paths still produce the same commit id.

The commit id should not change. The fixed author, committer and dates in `env()` are still set last, over the queue's committer variables. The extra `-c` merge settings do not affect `mktree` or `commit-tree`.

Doc updates for this fix:
- Extend the `git.rs` row in the `docs/invariants.md` Subprocess surfaces table: it also writes the start commit (`mktree`/`commit-tree`; objects only, no ref), including from blocking threads in the app and the cloud engine.
- Extend the `git.rs` bullet in the script's git band comment the same way.

## Why the failure got through

From `gh run list --workflow invariants.yml`:
- GitHub Actions does run the check: `.github/workflows/invariants.yml` runs `bash scripts/check_invariants.sh` (the root script forwards to `repos/aura-harness/scripts/`) on every push and PR to main.
- It has been red on main since 2026-12-05 02:41. The last green run is b1034abf07 (q1117). Every main push and PR run since then has failed, so a new violation looks like part of the existing red.
- The aura merge queue does not gate on GitHub checks. It lands on `.aura/queue-check.sh` (fmt, file size, build, tests, changelog fragments), and that script never runs `check_invariants.sh`. `git_ship`'s preship runs the same script.

The recommended follow-up goes in the report, not this change, because it changes every entry's checks: add `bash repos/aura-harness/scripts/check_invariants.sh` to `.aura/queue-check.sh` next to the size check. It takes seconds.

## Verification and ship

Run each of these from `repos/aura-harness`, after `git_start_task` and again after pulling main, since other entries may add new violations in the meantime:
- `bash scripts/check_invariants.sh` passes.
- `cargo fmt --all -- --check` and `bash scripts/check_file_size.sh` pass.
- `cargo clippy -p aura-exec-merge-queue -p aura-desktop -p aura-auth --all-targets -- -D warnings` passes.
- `cargo test -p aura-exec-merge-queue` (including `--test it empty_remote::`), `cargo test -p aura-desktop supervise` and `cargo test -p aura-auth os_keyring` pass.
- `cargo test -p aura-app unborn` and `cargo test -p aura-engine-cloud start` pass, because they call `start_commit_blocking`.

Then write `repos/aura-harness/changelog.d/fix-check-invariants-sh-on-main-rus551.md` with a `###` title and a `##### Fixed` note, and `git_ship`.
