---
name: Verified repository rename for channel projects
overview: Preserve checkout and queue identity, fix checkpoint credential delivery, and expose one verified refresh through Info → Project and the authorized agent tool.
created_at: 2026-12-07T17:49:23Z
updated_at: 2026-12-07T17:54:25Z
author: ecd1ef8f4e3e6aeffcbe191bc4d3a1203019f5bb32185b3362de4431b785c1fc
model: chatgpt/gpt-6.2-astra
machine: aura-rus657-ecd1
todos:
- id: auth
  content: Fix and test repository-scoped checkpoint retry.
  status: pending
- id: queue
  content: Bind runner writes to the pinned ID across resume and rename.
  status: pending
- id: binding
  content: Persist a verified canonical binding and rotate the original credential by ID.
  status: pending
- id: routing
  content: Expose the operation to an authorized channel agent.
  status: pending
- id: ui
  content: Expose the same operation in Info → Project, preserving the folder.
  status: pending
- id: verify
  content: Verify propagation and recovery boundaries, then ship.
  status: pending
---

# Verified repository rename for channel projects

Preserve checkout and queue identity, fix checkpoint credential delivery, and expose one verified refresh through Info → Project and the authorized agent tool.

## Todos

- [ ] Fix and test repository-scoped checkpoint retry.
- [ ] Bind runner writes to the pinned ID across resume and rename.
- [ ] Persist a verified canonical binding and rotate the original credential by ID.
- [ ] Expose the operation to an authorized channel agent.
- [ ] Expose the same operation in Info → Project, preserving the folder.
- [ ] Verify propagation and recovery boundaries, then ship.

<!-- end of generated header: edit below -->

## Identity and delivery
Pin GitHub’s numeric repository ID independently of the folder, queue and secret names. Verify a proposed canonical slug against that pin, retain the original placement and runner keys, and deliver the update to their existing clones without moving files or refs. Refuse ambiguous destinations and guard writes against concurrent refreshes.

## Entry points
Derive the original repository from trusted project or placement state. Show the persisted canonical name and link separately from the real folder. Do not treat a channel label, an installation ID, or a resumed entry as proof of repository identity.

## Verification
Exercise an unattended checkpoint retry and a rename with unpushed work and an existing entry, mismatch after resume, persistence and both entry points. Use fixtures only. Report affected-node recovery separately.
