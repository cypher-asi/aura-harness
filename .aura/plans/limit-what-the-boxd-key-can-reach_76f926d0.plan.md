---
name: Limit what the boxd key can reach
overview: 'Settle the open boxd-key gap in docs/aura-in-the-cloud.md: record what boxd''s API offers, and put the cloud hub in a boxd org of its own so no key the hub holds reaches HUB1. Doc-only change.'
created_at: 2026-12-11T02:31:11Z
author: f391ca2340917dc23072c2b05afab30ae3bd6538893f2fceae1b4b153f08273c
model: claude/claude-opus-5-5
machine: aura-rus839-f391
todos:
- id: doc
  content: Write the two-org design, findings, alternatives, asks, phases, tests and decisions into docs/aura-in-the-cloud.md
  status: pending
- id: changelog
  content: Add the changelog entry
  status: pending
- id: ship
  content: Ship through the merge queue
  status: pending
---

# Limit what the boxd key can reach

Settle the open boxd-key gap in docs/aura-in-the-cloud.md: record what boxd's API offers, and put the cloud hub in a boxd org of its own so no key the hub holds reaches HUB1. Doc-only change.

## Todos

- [ ] Write the two-org design, findings, alternatives, asks, phases, tests and decisions into docs/aura-in-the-cloud.md
- [ ] Add the changelog entry
- [ ] Ship through the merge queue

<!-- end of generated header: edit below -->

## What boxd offers (from `proto/boxd/api/v1/api.proto`, `token.rs`, `boxd/`)

- API keys are fenced to exactly one org (`CreateApiKey`: `org`, `kind` member/org, `expires_in_secs`), listed with `last_used_at`, revoked with `DeleteApiKey`.
- Nothing finer than an org: no key limited to machines, labels, verbs or a source; `Exec` takes no user and runs as the login user (sudo).
- Machines never move between orgs; making an org needs an interactive session.
- Non-isolated machines carry an in-machine boxd CLI signed in as the owner (and mint in-VM tokens); isolated ones carry nothing, permanently.
- Scheduled backups run on boxd's side.

## Design

Two orgs. `HUB1` lives alone, isolated and private, in a hub org only the desktops' own key reaches. The fleet (members, coordinators, `MRU1`, `BLD1`) stays in today's org; the hub holds a `member` key minted for it, fenced there, 90-day expiry, rotated by a desktop, deleted on deactivate. The hub never `Exec`s on itself: updates and repairs go through a desktop.

## Doc edits

- §2 diagram and hub bullet; §3 hub update; §4 activation step; §5 credentials table, handoff steps and a new subsection "Which boxd key reaches what" with findings, design, residual risk, rejected alternatives and the asks to boxd; §6 wire mismatch line.
- P6a owns the hub org and isolation (rules, activation checks, tests); P6b owns the fleet key (minting, confirmation, rotation, expiry, tests); P9 claim wording; P13 backups by boxd schedule and build attestation.
- Risks, decisions C24 and new C27 to C30, and §13's user steps.
- Changelog entry in `repos/aura-harness/changelog.d/`.
