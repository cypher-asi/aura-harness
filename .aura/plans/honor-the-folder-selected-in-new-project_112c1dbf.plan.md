---
name: Honor the folder selected in New Project
overview: Make explicit project creation use the selected canonical directory, not an enclosing registered checkout. Verify the form, persisted registry, and reloaded project list using temporary folders only.
created_at: 2026-12-07T03:14:30Z
author: 7f11d4e3e4afb0b001b21f992054ebfa7e6ce8ff4c240e235cbcbb31cc0ea5d1
model: chatgpt/gpt-6.2-astra
machine: aura-rus636-7f11
todos:
- id: lookup
  content: Fix explicit project lookup and align affected notices and documentation.
  status: pending
  phase: Implementation
- id: tests
  content: Cover nested Browse → Create, persisted list, duplicates and visible failures.
  status: pending
  phase: Verification
- id: ship
  content: Run Rust checks, add changelog and ship.
  status: pending
  phase: Delivery
---

# Honor the folder selected in New Project

Make explicit project creation use the selected canonical directory, not an enclosing registered checkout. Verify the form, persisted registry, and reloaded project list using temporary folders only.

## Todos

- [ ] Fix explicit project lookup and align affected notices and documentation.
- [ ] Cover nested Browse → Create, persisted list, duplicates and visible failures.
- [ ] Run Rust checks, add changelog and ship.

<!-- end of generated header: edit below -->

## Cause and fix
The Browse action in `form_modal/project.rs` fills the folder field and Create sends that path. The registry then calls `covering_project` in `registry/create.rs`. Inside a registered checkout this returns the parent project; existing tests in `registry/tests/folders.rs` explicitly expect that behavior. Use exact canonical folder equality for explicit opens, preserving duplicate reuse and revival for the same directory. Remove obsolete ancestor matching and update stale notices and documentation without changing implicit launch behavior.

## Verification and delivery
Exercise Browse → Create with a temporary checkout and nested directory. Verify the child and root have distinct project IDs, canonical paths and visible list entries after reopening the registry. Reopen each and verify no duplicate appears. Test an invalid or vanished folder produces visible feedback. Run affected Rust tests, formatting and Clippy, add the project changelog entry, and ship from the isolated workspace.
