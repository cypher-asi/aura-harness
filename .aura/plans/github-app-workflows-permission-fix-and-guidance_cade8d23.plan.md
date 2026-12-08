---
name: 'GitHub App workflows permission: fix and guidance'
overview: Cloud pushes use the hub's GitHub App installation token, not a user sign-in. The hub now asks for Workflows write on every mint with no setting, falls back without it when the installation hasn't granted it, and every workflow rejection names the fix.
created_at: 2026-12-08T18:24:11Z
updated_at: 2026-12-08T18:29:00Z
author: c8da05a2196b04fc72f879c3ab0cb043b22b31435a87ba350ea3ac3901624513
model: claude/claude-opus-5-5
machine: aura-rus716-c8da
todos:
- id: mint-fallback
  content: Ask for workflows on every mint, retry without it on GitHub's 422 'not granted', with a test
  status: completed
- id: remove-setting
  content: Remove the opt-in setting from config, .env.example, docs and tests
  status: completed
- id: hint
  content: Make the App workflow rejection hint name the approval and when the new token arrives
  status: completed
- id: docs
  content: Document where permissions come from and when a new one reaches tokens; changelog entry
  status: completed
- id: ship
  content: Run tests and clippy, then git_ship
  status: pending
---

# GitHub App workflows permission: fix and guidance

Cloud pushes use the hub's GitHub App installation token, not a user sign-in. The hub now asks for Workflows write on every mint with no setting, falls back without it when the installation hasn't granted it, and every workflow rejection names the fix.

## Todos

- [x] Ask for workflows on every mint, retry without it on GitHub's 422 'not granted', with a test
- [x] Remove the opt-in setting from config, .env.example, docs and tests
- [x] Make the App workflow rejection hint name the approval and when the new token arrives
- [x] Document where permissions come from and when a new one reaches tokens; changelog entry
- [ ] Run tests and clippy, then git_ship

<!-- end of generated header: edit below -->

## What is actually happening

Members push as `cypher-asi-aura[bot]` with an installation token the hub mints (`aura-engine-cloud/src/github/app.rs`). Each mint asked for a fixed list and added Workflows write only behind an opt-in setting, off by default. No user sign-in is involved, so a `/login github` command would not change what pushes use.

## Changes

- Every mint asks for contents, pull requests and workflows write. When GitHub answers 422 "permissions requested are not granted", the hub mints again without workflows, so other pushes keep working; the next mint asks again.
- The opt-in setting is removed from `aura-config`, `.env.example`, `docs/configuration.md` and `docs/invariants.md`.
- The `Workflows` evidence enum and the refusal check live in `github/workflows.rs`, keeping `app.rs` under 500 lines.
- The GitHub App workflow rejection hint names what to approve on GitHub and when the new token arrives.
- `docs/configuration.md` records that permissions come from the installation, never user scopes, and that a newly approved permission reaches machines at the next mint (at once after a restart, otherwise within 30 minutes).

## Decisions

- No `/login github`: pushes never use a user credential.
- Workflows write is always requested, at the user's request; an installation that doesn't grant it keeps agents out of `.github/workflows/`.
