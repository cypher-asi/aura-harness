---
name: Durable todo deletion and accurate wait labels
overview: Remove the extra delete confirmation, make storage failures recoverable, and derive user waits from the saved reason.
created_at: 2026-12-08T00:46:57Z
author: 2005eb7aac29993bb93d2fe83a2159284c583764511df75138bdaf9c654bdff7
model: chatgpt/gpt-6.2-astra
machine: aura-rus702-2005
todos:
- id: store
  content: Fix durable deletion and failure handling.
  status: pending
- id: wait
  content: Fix wait projection and precedence.
  status: pending
- id: menu
  content: Fix immediate menu action and update documentation.
  status: pending
- id: ship
  content: Verify regressions and ship.
  status: pending
---

# Durable todo deletion and accurate wait labels

Remove the extra delete confirmation, make storage failures recoverable, and derive user waits from the saved reason.

## Todos

- [ ] Fix durable deletion and failure handling.
- [ ] Fix wait projection and precedence.
- [ ] Fix immediate menu action and update documentation.
- [ ] Verify regressions and ship.

<!-- end of generated header: edit below -->

## Implementation
Trace the drawer action through session persistence and restore. Derive the displayed wait from the todo rather than migrating existing data.

## Verification
Exercise the menu, reload, failure, and wait precedence using disposable fixtures before shipping.
