---
name: Move billing without losing either repository’s work
overview: 'Verify the repository attached to #z-billing, reconcile both histories there, and retire the monorepo copy only after standalone and production-source checks pass.'
created_at: 2026-12-07T03:51:37Z
author: 2244fc05a97572d70fd48c12d6447459b957611e3e66dcc91e76090f4ab2416c
machine: local
todos:
- id: identity
  content: Verify the channel checkout and coordinate the destination handoff and ENG50 ownership.
  status: in_progress
  phase: Discovery
- id: reconcile
  content: Inventory local edits and reconcile billing histories in the destination channel.
  status: pending
  phase: Destination
- id: verify
  content: Verify standalone contents, tests and production source without triggering deployment.
  status: pending
  phase: Verification
- id: cleanup
  content: Recheck both tips, then remove the source and update verified references with ENG50.
  status: pending
  phase: Retirement
- id: report
  content: Check remaining monorepo routing and report paths, revisions, checks and blockers.
  status: pending
  phase: Retirement
---

# Move billing without losing either repository’s work

Verify the repository attached to #z-billing, reconcile both histories there, and retire the monorepo copy only after standalone and production-source checks pass.

## Todos

- [~] Verify the channel checkout and coordinate the destination handoff and ENG50 ownership.
- [ ] Inventory local edits and reconcile billing histories in the destination channel.
- [ ] Verify standalone contents, tests and production source without triggering deployment.
- [ ] Recheck both tips, then remove the source and update verified references with ENG50.
- [ ] Check remaining monorepo routing and report paths, revisions, checks and blockers.

<!-- end of generated header: edit below -->

## Identify both checkouts
The source is `repos/z-billing/` in aura-harness. `docs/monorepo.md` records an import from `cypher-asi/z-billing` at `6015af2`, first under `repos/aura-billing`. That record proves neither the channel’s current folder nor Render’s current source. Use the supported channel handoff for `ec97bf76-6d6c-46e3-a076-1ab380e75c6f`; have its agent report the configured folder, Git root, origin, branch, HEAD, worktrees and outstanding edits. If no cross-channel handoff is exposed, request a coordinator relay rather than writing to a guessed sibling checkout. Ask ENG50 which reference changes overlap their work.

## Preserve and reconcile
Inventory staged, unstaged, untracked and ignored local-only work on both sides with the checkout owners; do not expose secrets, reset a checkout, or copy private configuration into Git. Compare the import baseline, later standalone commits and the current monorepo subtree by path and blob. Transfer billing-only history on a new destination branch, accounting for the former prefix. Merge against standalone history without force-pushing; review conflicts and intentional differences with the owners. Leave existing local edits in place and block removal if any edits would be stranded.

## Prove the standalone result
In the destination channel, verify the reconciled tree against both inputs, including migrations, docs, lockfile and tests. Replace inherited CI/toolchain and disposable Postgres test support as needed. Run formatting, Clippy with warnings denied, and workspace tests including database integration on a disposable instance. Obtain read-only evidence of the production repository, branch, root and build inputs from the service owner; distinguish source dependencies from runtime billing API calls. Do not reconfigure or deploy. If landing a destination change would trigger deployment, stop before landing it.

## Retire the source only after verification
Require the landed standalone commit, test results, owner confirmation on edits and proof that production does not consume the monorepo subtree. Recheck for new commits on both sides immediately before removal. With ENG50, update active references including `.aura/queue-check.sh`, CI, CODEOWNERS, changelog routing and docs, while preserving historical records and runtime integrations. Verify queue routing for remaining projects and scan for broken paths before shipping. Report both verified paths, revisions, checks and any unmet gate to COO2.
