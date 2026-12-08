---
name: Fail closed for unsupported XYOLO
overview: Expose the unavailable host profile without turning it into an approval value agents could request.
created_at: 2026-12-08T16:21:01Z
author: 71b54e970ee7dbaf348f55d72a5a8d55652522ff13e79f0a623b1c2d02afb633
model: chatgpt/gpt-6.2-astra
machine: aura-rus709-71b5
todos:
- id: ui
  content: Add an unavailable profile row and regression coverage.
  status: pending
- id: docs
  content: Document the missing backend and write release notes.
  status: pending
- id: checks
  content: Run checks and queue the change.
  status: pending
---

# Fail closed for unsupported XYOLO

Expose the unavailable host profile without turning it into an approval value agents could request.

## Todos

- [ ] Add an unavailable profile row and regression coverage.
- [ ] Document the missing backend and write release notes.
- [ ] Run checks and queue the change.

<!-- end of generated header: edit below -->

## Runner boundary
The local executor has no supported owner-gated host profile. Leave execution, persistence and existing defaults unchanged. Show an unavailable row and document the host risk; verify selection cannot change settings.
