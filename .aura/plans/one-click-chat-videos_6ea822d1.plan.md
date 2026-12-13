---
name: One-click chat videos
overview: Use the existing checked system opener for chat videos without showing a file card or download modal.
created_at: 2026-12-13T17:03:50Z
author: e1212aac614e9826023b89079fcb2e8c303cd197dea0031b6db481e2a1d8979e
model: chatgpt/gpt-6.3-astra
machine: aura-rus938-e121
todos:
- id: open
  content: Share checked playback and route local and downloaded video clicks.
  status: pending
- id: verify
  content: Verify interactions, run checks and ship.
  status: pending
---

# One-click chat videos

Use the existing checked system opener for chat videos without showing a file card or download modal.

## Todos

- [ ] Share checked playback and route local and downloaded video clicks.
- [ ] Verify interactions, run checks and ship.

<!-- end of generated header: edit below -->

## Behavior
Detect local videos after file resolution and probing. Track pending video links separately from the visible detail, consume matching completions once and validate downloaded content before opening. Preserve non-video cards and error feedback.
## Verification
Exercise chat clicks with temporary files and the existing held opener, including duplicate replies and invalid media. Run formatting, size, crate tests and Clippy before queue submission.
