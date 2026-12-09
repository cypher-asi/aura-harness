---
name: Local yolo channel members get the user's full filesystem access
overview: 'At yolo (and xyolo), a channel agent running on this machine can read and write anywhere the user can, including the user''s own checkout. Its commands run without Landlock and its file tools accept any path. Every other agent keeps today''s limits: the main chat, headless and eval runs, cloud members, and members at ask or strict.'
created_at: 2026-12-09T21:36:14Z
author: 0e38bfee6bbad667c5d082f2c45caf88d204a65bb90676975070c2561c41563f
machine: local
todos:
- id: start
  content: git_start_task local-yolo-member-full-access
  status: completed
- id: traits
  content: Add ExecuteContext::host_access and with_host_access (aura-exec-traits)
  status: completed
- id: tools
  content: ToolContext::host_access; OS-wide sandbox and allowlist bypass when set; executor + cmd tests
  status: completed
- id: kernel
  content: KernelConfig::host_access_at_yolo, Kernel::has_host_access, confines_writes, single/batch wiring, kernel tests
  status: completed
- id: app
  content: acts_in_channel helper and flag in KernelParts::kernel for unscoped channel agents; unit test
  status: completed
- id: docs
  content: Doc comments, modes.rs, docs/cli.md, docs/invariants.md, changelog entry
  status: completed
- id: checks
  content: fmt, clippy -D warnings, tests for touched crates, file-size; fix KernelConfig literals
  status: completed
- id: ship
  content: git_ship and report to COO2
  status: in_progress
---

# Local yolo channel members get the user's full filesystem access

At yolo (and xyolo), a channel agent running on this machine can read and write anywhere the user can, including the user's own checkout. Its commands run without Landlock and its file tools accept any path. Every other agent keeps today's limits: the main chat, headless and eval runs, cloud members, and members at ask or strict.

## Todos

- [x] git_start_task local-yolo-member-full-access
- [x] Add ExecuteContext::host_access and with_host_access (aura-exec-traits)
- [x] ToolContext::host_access; OS-wide sandbox and allowlist bypass when set; executor + cmd tests
- [x] KernelConfig::host_access_at_yolo, Kernel::has_host_access, confines_writes, single/batch wiring, kernel tests
- [x] acts_in_channel helper and flag in KernelParts::kernel for unscoped channel agents; unit test
- [x] Doc comments, modes.rs, docs/cli.md, docs/invariants.md, changelog entry
- [x] fmt, clippy -D warnings, tests for touched crates, file-size; fix KernelConfig literals
- [~] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Where the limit lives today

ENG171 was blocked by two separate layers. Both were added on purpose.

- **Landlock on commands** (`crates/exec/aura-exec-tools/src/confine/mod.rs`). At the `yolo` approval level, `Kernel::confines_writes` (`aura-agent-kernel/src/kernel/tools/shared.rs`) sets `ExecuteContext::confine_writes`. `run_command` then starts the process on a Landlock-restricted thread. That thread can write only in the workspace (the member's worktree plus its git dirs), temp folders and tool caches. This is the designed meaning of `yolo` (`ApprovalLevel::confines_writes`, `docs/invariants.md` "yolo commands are confined, not trusted", `docs/cli.md`): nothing asks first, so the OS bounds what an unasked command can damage. `xyolo` was added later (commit `0ac0828fb`) as the level that is deliberately unconfined. Confined commands also skip the binary allowlist (`fs_tools/cmd/policy.rs`), because the confinement already bounds them.
- **The file-tool `Sandbox`** (`aura-exec-tools/src/sandbox.rs`, built in `ToolExecutor::build_sandbox` in `executor.rs`). `write_file`, `edit_file`, `read_file`, `run_command`'s `cwd` and the rest only accept paths under the workspace root at **every** approval level, even `xyolo`. The only way past it is the cloud microVM's `bypass_allowlists`, which uses `/` as the root. Its purpose is multi-tenant containment on cloud nodes. Locally it means a member can't touch the user's checkout through file tools at all.

Members start at `yolo` by default (`harness::initial_approval_level`), and their workspace is their worktree (`isolation/member.rs`). So a member can write files only in its worktree. It could still make branches in the user's repo because Landlock leaves the shared git common dir writable.

Two more guards stay as they are. The git tools' `CheckoutGuard` refuses to commit, push or branch in the user's checkout. `push_guard` refuses raw `git push` at any level. Both protect the merge-queue flow, not filesystem access.

## What changes

A kernel gets a new flag, `KernelConfig::host_access_at_yolo` (default `false`). When the flag is set and the live approval level is `yolo` or `xyolo`, the agent has the user's reach:

- `Kernel::confines_writes` returns false, so commands run without Landlock.
- A new `ExecuteContext::host_access` (builder `with_host_access`) is set from a new `Kernel::has_host_access()` in both the single path (`kernel/tools/single.rs`) and the batch path (`kernel/tools/batch.rs`).
- `ToolExecutor::build_sandbox` takes the OS-wide root when `ctx.host_access` is set, as it already does for `bypass_allowlists`. Relative paths still resolve in the worktree, so the default of working in its own worktree is unchanged. The executor copies the flag into a new `ToolContext::host_access`.
- `enforce_command_policy` bypasses the command and binary allowlists when `ctx.host_access` is set, exactly as it does for confined commands today. Without this, lifting the confinement would newly refuse binaries that aren't on the dev-loop allowlist.

The approval level is read on each call, so switching a member to `ask` or `strict` brings back the workspace sandbox (and approval prompts) at its next call. Calls the user approved at a prompt stay unconfined, as before.

`KernelParts::kernel` in `crates/surface/aura-app/src/harness/kernel.rs` sets the flag only for unscoped kernels (never the headless `ScopedTools` path, which must keep its sandbox narrow) whose agent, or an agent above it in `parent_chain`, is in `hub.channel_members`. This covers members, coordinators and their `task` subagents, the same channel test `checkout_guard` uses. That check moves into a small pure function, `acts_in_channel(members, agent_id, parent_chain)`, so it can be unit tested.

Untouched: the user's main chat agent, headless `aura -p`, eval and compare runs (which rely on yolo confinement plus `RunScratch` isolation), cloud members (their kernel runs on aura-node), local members at `ask` or `strict`, and the policy tables in `event_loop/modes.rs`. That last one means that where Landlock is unavailable (outside Linux), a yolo member's commands still ask first, as today.

## Tests

- **Kernel** (new `aura-agent-kernel/src/kernel/host_access_tests.rs`, registered in `kernel/mod.rs`): a recording `Executor` captures the `ExecuteContext` of a `run_command` proposal. With the flag set at `yolo`, `confine_writes` is false and `host_access` is true. With the flag unset at `yolo`, `confine_writes` is true and `host_access` is false. With the flag set at `ask`, `host_access` is false. Table-driven over the levels.
- **Executor** (`aura-exec-tools/src/executor/tests.rs`): `write_file` to an absolute path in a sibling temp dir outside the workspace succeeds with `host_access` and fails with a sandbox violation without it. This covers both cases the brief asks for.
- **Command policy** (`fs_tools/cmd/tests/hooks.rs`): with `host_access` and no confinement, an unlisted binary runs and a `cwd` outside the workspace is accepted. Without either flag, the allowlist still refuses it.
- **App** (`aura-app/src/harness/tests.rs`): `acts_in_channel` is true for a member and for a subagent whose chain holds one, and false for an agent with no channel ancestry.

## Docs and changelog

- Update the doc comment on `ApprovalLevel::Yolo` and the doc of `KernelConfig::approval`/`PolicyConfig::approval`. Leave the user-visible `description()` string alone, so UI snapshots don't churn.
- Update the module doc in `event_loop/modes.rs`, the yolo bullet in `docs/cli.md`, and the yolo paragraph in `docs/invariants.md` to state the channel-agent exception.
- Write the changelog entry at `repos/aura-harness/changelog.d/<branch tail>.md`.

## What it guards, and what to report

Confinement stopped an unasked command from overwriting files outside the agent's folder: the user's working tree (possibly with uncommitted edits or files open in an editor) and other members' worktrees. With this change a yolo channel agent can do that, as the user asked. Writes made through file tools are still checkpointed by the member's file-change hook and serialized per path by `path_locks`, so `/rewind` can restore them. Commits in the user's checkout through git tools, and raw pushes, stay refused. The POLICIES view still reads "confined to the folder" for a member. That is a UI follow-up, left out of this change.

A running member gets the access only after the app restarts on the new build. Kernels are built with the flag, and resumed members get new kernels at startup. No per-member restart is needed after that.

## Checks

From `repos/aura-harness`: `cargo fmt`, then `cargo clippy --workspace --all-targets -- -D warnings`, then `cargo test -p aura-exec-traits -p aura-exec-tools -p aura-agent-kernel -p aura-app`, then `bash scripts/check_file_size.sh`. Adding the `KernelConfig` field may break struct literals that list every field. Fix any the compiler reports. Ship with `git_ship`.
