---
name: Readable channel notices
overview: Pair redundant harness notices with member posts in the terminal view without changing delivery or history.
created_at: 2026-12-22T02:49:26Z
author: 80417e17bb570199cb1182c2f3a72c089978e79ceeb27ea535aacddeaf0c4fda
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-39
todos:
- id: render
  content: Implement display-only matching and summaries.
  status: pending
- id: test
  content: Test the channel renderer and run formatting and Clippy.
  status: pending
- id: ship
  content: Submit via the merge queue.
  status: pending
---

# Readable channel notices

Pair redundant harness notices with member posts in the terminal view without changing delivery or history.

## Todos

- [ ] Implement display-only matching and summaries.
- [ ] Test the channel renderer and run formatting and Clippy.
- [ ] Submit via the merge queue.

<!-- end of generated header: edit below -->

## Approach
Use the merged channel timeline to match automated echoes one-to-one by author, content and event proximity. Summarize known recovery failures in the rendered post and retain the full text for inspection. Leave unrelated messages intact.
## Verification
Exercise screenshot-style notices, narrow rendering, separate events and ordinary messages before queue submission.
