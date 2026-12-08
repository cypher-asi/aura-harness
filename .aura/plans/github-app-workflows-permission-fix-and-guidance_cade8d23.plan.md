---
name: 'GitHub App workflows permission: fix and guidance'
overview: Cloud pushes use the hub's GitHub App installation token, not a user sign-in, so instead of a `/login github` command the hub learns to survive an unapproved Workflows permission and every workflow rejection names the exact fix.
created_at: 2026-12-08T18:24:11Z
author: c8da05a2196b04fc72f879c3ab0cb043b22b31435a87ba350ea3ac3901624513
model: claude/claude-opus-5-5
machine: aura-rus716-c8da
todos:
- id: mint-fallback
  content: Retry the mint without workflows on GitHub's 422 'not granted', with a test
  status: pending
- id: hint
  content: Make the App workflow rejection hint name the setting, approval and restart
  status: pending
- id: docs
  content: Document where permissions come from and when a new one reaches tokens; changelog entry
  status: pending
- id: ship
  content: Run tests and clippy for aura-engine-cloud and aura-exec-tools, then git_ship
  status: pending
---

# GitHub App workflows permission: fix and guidance

Cloud pushes use the hub's GitHub App installation token, not a user sign-in, so instead of a `/login github` command the hub learns to survive an unapproved Workflows permission and every workflow rejection names the exact fix.

## Todos

- [ ] Retry the mint without workflows on GitHub's 422 'not granted', with a test
- [ ] Make the App workflow rejection hint name the setting, approval and restart
- [ ] Document where permissions come from and when a new one reaches tokens; changelog entry
- [ ] Run tests and clippy for aura-engine-cloud and aura-exec-tools, then git_ship

<!-- end of generated header: edit below -->

## What is actually happening

Members push as `cypher-asi-aura[bot]` with an installation token the hub mints (`aura-engine-cloud/src/github/app.rs`). Each mint asks for a fixed list, `contents` and `pull_requests` write, and adds `workflows: write` only when `AURA_GITHUB_APP_WORKFLOWS=1` is set where the hub runs. No user sign-in is involved, so a `/login github` command would not change what pushes use.

## Changes

- `mint_scoped`: when the hub asks for `workflows` and GitHub answers 422 "permissions requested are not granted", mint again without it and log a warning naming the installation, instead of treating the repository as not installed (which today would unlink every push the moment the setting is turned on before the installation accepts).
- Move the `Workflows` evidence enum and its test to `github/workflows.rs` to keep `app.rs` under 500 lines.
- The GitHub App workflow rejection hint (`aura-exec-tools/src/git_tool/push/workflow.rs`) names the fix: `AURA_GITHUB_APP_WORKFLOWS=1` in the hub's `.env`, the installation accepting Workflows write, and a restart.
- `docs/configuration.md` records that permissions come from the installation plus the hub's requested list, never user scopes, and that a newly approved permission reaches machines at the next mint (at once after a restart, otherwise within 30 minutes).

## Decisions

- No `/login github`: pushes never use a user credential. Revisit if user-token pushes are added.
- The hub keeps `workflows` opt-in instead of asking whenever the installation has it: the docs make it opt-in on purpose, since a workflow change can read Actions secrets.
