---
name: Fetch pinned Git history on cloud machines
overview: Try a credential-free exact GitHub commit fetch before preparing desktop bundles. Keep existing fallback behavior for unavailable or local history.
created_at: 2026-12-13T05:55:26Z
author: afc3749af3cd6eaee58bc2028d3157a721564f66bac4668cb1f13ee323a9b765
model: chatgpt/gpt-6.3-astra
machine: aura-rus929-afc3
todos:
- id: fetch
  content: Add shared pinned fetch primitive.
  status: pending
- id: paths
  content: Integrate lazy snapshot and placement transfers.
  status: pending
- id: verify
  content: Verify disposable fixtures, document and ship.
  status: pending
---

# Fetch pinned Git history on cloud machines

Try a credential-free exact GitHub commit fetch before preparing desktop bundles. Keep existing fallback behavior for unavailable or local history.

## Todos

- [ ] Add shared pinned fetch primitive.
- [ ] Integrate lazy snapshot and placement transfers.
- [ ] Verify disposable fixtures, document and ship.

<!-- end of generated header: edit below -->

## Transfer
Validate canonical GitHub URLs and full object IDs. Fetch into the workspace without moving refs, verify the commit, then use the pinned checkout. Defer snapshot bundles until fetch failure, and keep fresh placement local-work handling intact.
## Verification
Exercise disposable repositories with moved branches and unavailable commits. Run cloud crate tests and lint, document behavior and submit to the merge queue.
