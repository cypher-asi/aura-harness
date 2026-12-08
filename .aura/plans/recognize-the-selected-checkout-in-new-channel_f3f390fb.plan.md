---
name: Recognize the selected checkout in New Channel
overview: Detect the existing Git worktree for a selected folder and show its root in New Channel. Use the checkout without a URL, while keeping the channel’s working directory at the exact folder selected.
created_at: 2026-12-07T03:17:06Z
author: 132ad4b20e2b5d42ef2c8dacf8b1b0ef6ccba46af212f0a66cf65b60f472c931
model: chatgpt/gpt-6.2-astra
machine: aura-rus637-132a
todos:
- id: probe
  content: Connect folder selection to a read-only, selection-scoped checkout probe.
  status: pending
  phase: Implementation
- id: form
  content: Display and submit the detected checkout while retaining the exact project folder.
  status: pending
  phase: Implementation
- id: ship
  content: Test selection, creation and persisted folder identity; run checks and ship.
  status: pending
  phase: Verification
---

# Recognize the selected checkout in New Channel

Detect the existing Git worktree for a selected folder and show its root in New Channel. Use the checkout without a URL, while keeping the channel’s working directory at the exact folder selected.

## Todos

- [ ] Connect folder selection to a read-only, selection-scoped checkout probe.
- [ ] Display and submit the detected checkout while retaining the exact project folder.
- [ ] Test selection, creation and persisted folder identity; run checks and ship.

<!-- end of generated header: edit below -->

## Selection and detection
The form currently chooses a project in `channel_form/chooser.rs` and independently chooses a repository in `channel_form/repo.rs`. The backend already accepts `ChannelRepoSetup::Existing { url: None }` and checks `git rev-parse --show-toplevel` without changing the checkout. Reuse that read-only probe at the app boundary for selection; do not infer a checkout from a `.git` directory or copy a remote URL into the form.

Tie the detection result to the current folder and selection generation. Clear it immediately on reselection and ignore late replies. Show the detected checkout root, including for linked worktrees and repositories without an origin. Keep the existing manual choices for non-repositories. Leave shared picker navigation to RUS636.

## Creation and persistence
Keep the project folder separate from the worktree root. The current `ProjectOpened` contract permits returning a containing project; ensure the channel flow resolves the selected folder exactly rather than silently persisting its parent. Use the existing channel-to-project association for persistence rather than storing another copy of a remote URL.

## Verification
Exercise root, nested folder, linked worktree, non-repository, and rapidly changed selections. Check the rendered form and create event, then read the created channel and project back to verify the working folder. Assert no nested repository or remote was created. Run focused tests, format and Clippy, add the project changelog fragment and ship.
