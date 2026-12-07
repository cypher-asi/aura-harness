---
name: Expose the existing model picker as agent tools
overview: Add tools to inspect available models and select one for the calling agent, using the same choices and scope as the interactive picker.
created_at: 2026-12-07T19:44:58Z
author: 2ab0536a1c6bcc8438ac5a66f1985ca815649dde64178ca0342509cdea2df103
machine: local
todos:
- id: dedupe
  content: Recheck the target and queue for an equivalent submission.
  status: completed
  phase: Integration
- id: tools
  content: Expose listing and selection through the existing scoped picker logic.
  status: completed
  phase: Integration
- id: verify
  content: Test scope and dispatch, run checks, and ship one entry.
  status: in_progress
  phase: Verification
---

# Expose the existing model picker as agent tools

Add tools to inspect available models and select one for the calling agent, using the same choices and scope as the interactive picker.

## Todos

- [x] Recheck the target and queue for an equivalent submission.
- [x] Expose listing and selection through the existing scoped picker logic.
- [~] Test scope and dispatch, run checks, and ship one entry.

<!-- end of generated header: edit below -->

## What already exists
The isolated checkout contains the model picker, and merged PR #790 makes dispatch and retries honor the receiving chat’s choice. A search of local branches, commit history and GitHub PRs found no RUS667 submission for selector tools. The `task` tool already accepts a one-run model override; keep that separate. Recheck the queue and target before implementing and reuse any equivalent work that has appeared.

## Share the picker, not its UI
Register `list_models` and `select_model` alongside the agent tools in `crates/exec/aura-exec-tools` under `repos/aura-harness`. Use a runtime hook to reach the app’s model state; do not read credentials, infer availability from a static catalog, or simulate a UI click. Listing should return picker IDs, availability and the caller’s effective choice. Selecting should resolve and validate a provided ID with `ModelSelection` in `crates/surface/aura-app/src/model_selection`, use the same scoped persistence path as `event_loop/handlers/models.rs`, and return the resulting ID. Do not change the running call, application default or focused chat merely because it is visible. Retain the existing inheritance rules. The conservative default is caller-only selection, not arbitrary peer control.

## Verify scope at dispatch
Cover tool registration, missing runtime support, an unavailable model, and two chats with different choices. Verify that rejection leaves state unchanged, and a valid choice applies to the caller’s next turn and retry without overriding another member’s explicit choice. Run focused crate tests and Clippy, add the project changelog entry and ship once.
