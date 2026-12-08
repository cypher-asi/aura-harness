---
name: Keep nested channel directories distinct from project roots
overview: Save the chosen directory independently of the project ID and use the deepest enclosing registered root for project membership.
created_at: 2026-12-07T11:04:17Z
author: 132ad4b20e2b5d42ef2c8dacf8b1b0ef6ccba46af212f0a66cf65b60f472c931
model: chatgpt/gpt-6.2-astra
machine: aura-rus637-132a
todos:
- id: types
  content: Define the channel directory in shared events, summaries and storage types.
  status: pending
- id: ui
  content: Resolve the deepest project and retain the picked directory in the form.
  status: pending
- id: app
  content: Persist and apply the channel directory in backend placement and summaries.
  status: pending
- id: store
  content: Handle storage defaults and record updates and test persistence.
  status: pending
- id: ship
  content: Integrate, test and ship.
  status: pending
---

# Keep nested channel directories distinct from project roots

Save the chosen directory independently of the project ID and use the deepest enclosing registered root for project membership.

## Todos

- [ ] Define the channel directory in shared events, summaries and storage types.
- [ ] Resolve the deepest project and retain the picked directory in the form.
- [ ] Persist and apply the channel directory in backend placement and summaries.
- [ ] Handle storage defaults and record updates and test persistence.
- [ ] Integrate, test and ship.

<!-- end of generated header: edit below -->

## Selection and persistence
Carry an optional working directory through create, edit, storage and channel summaries. Legacy records without it retain project-root behavior. Match ancestors by path components, not string prefix. Keep the existing registration flow outside known projects.

## Verification
Exercise nested roots and siblings, picking a descendant in the real browser and reopening a saved channel. Verify the coordinator and checkout setup use the selected folder.
