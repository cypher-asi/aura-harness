---
name: Policies panel shows host access for local yolo channel agents
overview: The POLICIES tab says "confined to the folder" for a local channel agent at yolo or xyolo, which is wrong since the host-access change. Send whether the kernel has host access in the policy view and render it as unconfined, host-wide; everyone else's panel stays as it is.
created_at: 2026-12-09T22:16:57Z
author: 0e38bfee6bbad667c5d082f2c45caf88d204a65bb90676975070c2561c41563f
machine: local
todos:
- id: start
  content: git_start_task from aura/local-yolo-member-full-access-0e38bfee
  status: completed
- id: view
  content: PolicyView::host_access field
  status: completed
- id: kernel
  content: Kernel::has_host_access pub; kernel test asserts it
  status: completed
- id: app
  content: send_policies_of sets host_access from the kernel
  status: completed
- id: render
  content: Renderer Commands fact shows unconfined host access; renderer tests
  status: completed
- id: checks
  content: Changelog, fmt, clippy, tests, file size
  status: completed
- id: ship
  content: git_ship and report to COO2
  status: in_progress
---

# Policies panel shows host access for local yolo channel agents

The POLICIES tab says "confined to the folder" for a local channel agent at yolo or xyolo, which is wrong since the host-access change. Send whether the kernel has host access in the policy view and render it as unconfined, host-wide; everyone else's panel stays as it is.

## Todos

- [x] git_start_task from aura/local-yolo-member-full-access-0e38bfee
- [x] PolicyView::host_access field
- [x] Kernel::has_host_access pub; kernel test asserts it
- [x] send_policies_of sets host_access from the kernel
- [x] Renderer Commands fact shows unconfined host access; renderer tests
- [x] Changelog, fmt, clippy, tests, file size
- [~] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Why the label is wrong

The Commands fact in the POLICIES tab (`crates/ui/aura-ui-terminal/src/renderer/policies.rs`, `push_status`) reads only `PolicyView::commands_confined`. The app fills that field in `event_loop/policies.rs` from `modes::commands_confinable()`, which only says whether this machine supports Landlock. Since the host-access change (`aura/local-yolo-member-full-access-0e38bfee`, still in the merge queue), a kernel built with `KernelConfig::host_access_at_yolo` runs at yolo or xyolo with unconfined commands and an OS-wide file sandbox. The panel can't tell, so it still says "confined to the folder".

## Branch

That change hasn't landed on main yet, so this work builds on top of it. `git_start_task` starts a new task branch from `aura/local-yolo-member-full-access-0e38bfee` (target set to that branch). `git_ship` then merges main in and queues it. If the first change lands first, the queue merges this one cleanly on top.

## Changes

- **View** (`crates/ui/aura-ui/src/events/views/policies.rs`): add `PolicyView::host_access: bool`, documented as "the agent's commands and file tools reach anything the user can (a local channel agent at yolo or xyolo)". It defaults to `false`, and the existing literals use `..PolicyView::default()`, so desktop snapshots and other literals don't change.
- **Kernel** (`aura-agent-kernel/src/kernel/tools/shared.rs`): make `Kernel::has_host_access` `pub` with `#[must_use]`, so the app can ask the kernel itself. It is the same check the tool calls use, so the panel can't drift from what is enforced.
- **App** (`event_loop/policies.rs::send_policies_of`): build the view as `PolicyView { host_access: kernel.has_host_access(), ..policy_view(...) }`. `policy_view` and the cloud view stay as they are, so cloud agents and every non-channel agent keep `host_access: false`. The view is already sent again after every mode or approval switch (`modes::switch` calls `send_policies_of`), so the label follows the agent's level.
- **Renderer** (`push_status`): when `view.host_access` is set, the Commands fact reads "unconfined · commands and files reach anything you can", flagged with the accent like other flags. Otherwise the fact keeps today's two texts.

## Tests

- **Renderer** (`renderer/policies.rs` tests): with `host_access: true` at yolo, the screen shows the unconfined text and not "confined to the folder", and the text takes the flag style. With the default view at yolo it still shows "confined to the folder".
- **Kernel** (`kernel/host_access_tests.rs`): extend the level table so `kernel.has_host_access()` matches the expected value too. That covers the accessor the panel reads.

## Changelog and checks

- Add an entry in `repos/aura-harness/changelog.d/<branch tail>.md`.
- Run `cargo fmt`, then `cargo clippy --workspace --all-targets -- -D warnings`, then `cargo test -p aura-ui -p aura-ui-terminal -p aura-agent-kernel -p aura-app` (with the harness's `GIT_CONFIG_*` variables unset, as before), then `bash scripts/check_file_size.sh`.
- Ship with `git_ship`.
