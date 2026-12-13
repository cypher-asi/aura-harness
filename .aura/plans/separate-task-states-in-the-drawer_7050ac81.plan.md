---
name: Separate task states in the drawer
overview: Count only running work as active and group the remaining open to-dos by who can move them.
created_at: 2026-12-13T17:05:24Z
author: 545dc48270a053c7bd1e3e6f143be0f211e75c1cfaae26a4598ef7fa7d41e574
model: chatgpt/gpt-6.3-astra
machine: aura-rus940-545d
todos:
- id: groups
  content: Classify and render counted groups.
  status: pending
- id: verify
  content: Validate mixed state renders and interactions.
  status: pending
- id: ship
  content: Run checks and queue the change.
  status: pending
---

# Separate task states in the drawer

Count only running work as active and group the remaining open to-dos by who can move them.

## Todos

- [ ] Classify and render counted groups.
- [ ] Validate mixed state renders and interactions.
- [ ] Run checks and queue the change.

<!-- end of generated header: edit below -->

## Approach
Use the existing TodoView state and wait metadata in the shared desktop renderer. Keep open-row pagination separate from the active count, and retain history and merge rows.
## Verification
Exercise an in-memory drawer through 2/8/4, idle and ready transitions. Check interaction tests, golden renders, formatting and lint before queueing.
