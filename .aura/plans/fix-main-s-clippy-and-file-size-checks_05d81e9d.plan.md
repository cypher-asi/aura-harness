---
name: Fix main's clippy and file-size checks
overview: Split `turn_task` in `start_work.rs` into named steps so it is under clippy's 50-line limit, and turn `fs_tools/cmd/wait.rs` into a module directory so no file passes 500 lines, with no change in behaviour.
created_at: 2026-12-01T23:15:10Z
author: 2dba08b6a981c0df9f88776c61869acb5765cac0d37929721f71d6d9962806a5
model: claude/claude-opus-5-5
machine: aura-rus214-2dba
todos:
- id: split-turn-task
  content: Extract turn_preamble from turn_task in start_work.rs
  status: pending
- id: split-wait
  content: Move wait.rs to wait/mod.rs with pipes.rs and group.rs submodules
  status: pending
- id: changelog
  content: Add changelog.d entry for the branch
  status: pending
- id: verify
  content: Run fmt, clippy, aura-exec-tools and aura-app tests, and the file-size check
  status: pending
- id: ship
  content: git_ship and report to COO2 when the queue lands it
  status: pending
---

# Fix main's clippy and file-size checks

Split `turn_task` in `start_work.rs` into named steps so it is under clippy's 50-line limit, and turn `fs_tools/cmd/wait.rs` into a module directory so no file passes 500 lines, with no change in behaviour.

## Todos

- [ ] Extract turn_preamble from turn_task in start_work.rs
- [ ] Move wait.rs to wait/mod.rs with pipes.rs and group.rs submodules
- [ ] Add changelog.d entry for the branch
- [ ] Run fmt, clippy, aura-exec-tools and aura-app tests, and the file-size check
- [ ] git_ship and report to COO2 when the queue lands it

<!-- end of generated header: edit below -->

## What fails on main today

Main (`bfedc00b8`) fails two of the repo's checks. Running `bash repos/aura-harness/scripts/check_file_size.sh` reports a single file: `crates/exec/aura-exec-tools/src/fs_tools/cmd/wait.rs` at 501 lines. On the clippy side, the function over the limit in `crates/surface/aura-app/src/event_loop/start_work.rs` is `turn_task`. Clippy counts code lines in the body, leaving out blank and comment-only lines, and that comes to 54 for `turn_task`. `start_work` in the same file counts exactly 50, which is allowed, so it stays as it is.

**Conflicts checked.** RUS213's queued branch `aura/members-work-in-channel-repo-rus213` changes `confine`, `channels/prompt.rs`, `isolation/member.rs` and docs. It does not touch `start_work.rs` or `wait.rs`. No other unmerged `aura/*` branch touches either file. So this work builds on main and doesn't need to wait for anyone. `.aura/queue-check.sh` is not touched.

The work happens on the current branch `aura/fix-main-s-clippy-and-file-size-checks-rus214`, which already sits at origin/main and is named for this task.

## Step 1: Split `turn_task` into named steps

The block that builds the turn's preamble moves into its own function. That block is the member status, the open todos for a coordinator, and the channel digest when the prompt mentions the agent:

```rust
/// What rides in the prompt rather than the system prompt: ...
async fn turn_preamble(
    state: &LoopState<'_>,
    session: &AgentSession,
    prompt: &Prompt,
) -> Option<String>
```

The existing comment about the provider's prompt cache moves with the block and becomes the doc comment. In `turn_task` the block becomes `prompt.preamble = turn_preamble(state, session, &prompt).await;`. The calls run in the same order as before, so behaviour is unchanged. This drops `turn_task` to about 45 counted lines. No lint is allowed and no lines are squeezed.

## Step 2: Turn `wait.rs` into a module directory

`fs_tools/cmd/wait.rs` becomes `fs_tools/cmd/wait/` with one file per concern:

- `wait/mod.rs` keeps the run entry points (`cmd_run_with_threshold`, `cmd_run`, `run_program`, `cmd_run_shell_script`), `wait_with_threshold`, the timeout types and messages (`WaitFail`, `TimedOut`, `timeout_message`, `push_output`, `finish_wait`), and the hard-timeout wait (`wait_with_hard_timeout`, `Watched`, `watch_child`, `deadline_hit`). That is about 330 lines.
- `wait/pipes.rs` covers reading a child's pipes with capped memory: `PIPE_KEEP_BYTES`, `Kept`, `read_capped`, `READER_GRACE`, `reader_finished`, `finish_reader`, `take_kept` and `spawn_reader`.
- `wait/group.rs` covers killing the process group: `end_group`, `signal_group` and `killed_status`.

The file-level docs stay on `mod.rs`, and each new file gets a one-line `//!` summary. Code moves as it is. The only edits are `use` paths and visibility. Helpers in the new files are `pub(super)`. `PIPE_KEEP_BYTES` and `read_capped` are `pub(in crate::fs_tools::cmd)`, and `wait/mod.rs` re-exports them as `pub(super) use pipes::read_capped;` plus `#[cfg(test)] pub(super) use pipes::PIPE_KEEP_BYTES;`. That way `cmd/tests/mod.rs` (`use super::wait::{cmd_run, cmd_run_shell_script, read_capped, PIPE_KEEP_BYTES}`), `run.rs` and `stop.rs` keep compiling unchanged, and a non-test build has no unused import. Gating the constant's re-export on test builds is the safe choice here.

## Step 3: Changelog and verification

A changelog entry goes in `repos/aura-harness/changelog.d/fix-main-s-clippy-and-file-size-checks-rus214.md`, written in the style of `make-main-pass-its-checks-rus212.md` under a "Fixed" heading.

These commands run from `repos/aura-harness` before shipping:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-exec-tools fs_tools::cmd`, which covers pipes, timeouts and stop through the moved code.
- `cargo test -p aura-app event_loop`, run as a sanity pass over the turn-start path.
- `bash scripts/check_file_size.sh`

Then `git_ship` puts the branch in the merge queue. GitHub isn't polled; the queue reports whether the entry landed or failed.

## What could go wrong

If clippy turns up other over-limit functions or warnings on main that weren't in the report, they get fixed the same way in this branch and named in the report. If the re-export visibility doesn't compile as planned, the fallback is to make `pipes` a `pub(super) mod` and point the one test import at `super::wait::pipes`.
