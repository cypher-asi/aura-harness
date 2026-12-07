---
name: Use the Projects folder picker in channel drafts
overview: Show the picked folder immediately; save the exact matching project only on submission.
created_at: 2026-12-07T10:46:15Z
author: 132ad4b20e2b5d42ef2c8dacf8b1b0ef6ccba46af212f0a66cf65b60f472c931
model: chatgpt/gpt-6.2-astra
machine: aura-rus637-132a
todos:
- id: picker
  content: Connect the shared picker and reconcile the chosen directory.
  status: pending
- id: tests
  content: Cover picker-to-panel selection and persistence.
  status: pending
- id: ship
  content: Run checks and ship.
  status: pending
---

# Use the Projects folder picker in channel drafts

Show the picked folder immediately; save the exact matching project only on submission.

## Todos

- [ ] Connect the shared picker and reconcile the chosen directory.
- [ ] Cover picker-to-panel selection and persistence.
- [ ] Run checks and ship.

<!-- end of generated header: edit below -->

## Picker and draft
Route the channel Project field to the shared folder browser. Match folder paths rather than labels and retain the selected path while a new project is being registered. Preserve checkout detection for creation.

## Verification
Exercise the picker callback, draft display, submit and cancel paths, and persisted project identity.
