---
name: Explain a busy cloud turn in chat
overview: Carry a safe observation from the node’s busy response into the actual wait timeout; distinguish this start attempt from queued followups.
created_at: 2026-12-07T05:59:31Z
author: 2d1851c5483ad1d32e142194a7834fe56add09ac4994e7f77ece7684e826ff62
model: chatgpt/gpt-6.2-astra
machine: aura-rus643-2d18
todos:
- id: trace
  content: Trace busy response through the hub to chat.
  status: pending
- id: implement
  content: Add bounded diagnostics and deterministic coverage.
  status: pending
- id: ship
  content: Run focused checks and submit to the merge queue.
  status: pending
---

# Explain a busy cloud turn in chat

Carry a safe observation from the node’s busy response into the actual wait timeout; distinguish this start attempt from queued followups.

## Todos

- [ ] Trace busy response through the hub to chat.
- [ ] Add bounded diagnostics and deterministic coverage.
- [ ] Run focused checks and submit to the merge queue.

<!-- end of generated header: edit below -->

## Scope
Keep the single-run guard and legacy-node compatibility. Return only closed-vocabulary activity from the blocking run, not arguments, output or error text. Test the timeout and its chat presentation locally, without touching RUS637.
