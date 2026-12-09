---
name: Resolve shared dependency gate failures
overview: 'Remediate shared dependency findings on #884 and share the same commit with #883. Keep the existing security and license checks unchanged.'
created_at: 2026-12-08T17:25:30Z
author: 0d67cd8c4f75fbd796780f8c4f7e0e8eb1c83c4f06087344d222e15e537a699c
model: chatgpt/gpt-6.2-astra
machine: aura-rus712-0d67
todos:
- id: trace
  content: Trace blockers and decide safe compatible updates.
  status: pending
- id: update
  content: Update dependencies and resolve incompatible paths.
  status: pending
- id: verify
  content: Run dependency gates, tests and integrate the fix on both PRs.
  status: pending
---

# Resolve shared dependency gate failures

Remediate shared dependency findings on #884 and share the same commit with #883. Keep the existing security and license checks unchanged.

## Todos

- [ ] Trace blockers and decide safe compatible updates.
- [ ] Update dependencies and resolve incompatible paths.
- [ ] Run dependency gates, tests and integrate the fix on both PRs.

<!-- end of generated header: edit below -->

## Approach
Trace vulnerable versions to their workspace users. Apply patched compatible releases first, then identify migrations required by major-version or maintenance advisories. Verify the actual CI commands without new ignores, weaker checks, or changes to zpay before shipping.
