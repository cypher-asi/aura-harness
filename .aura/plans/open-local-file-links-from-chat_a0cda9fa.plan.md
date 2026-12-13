---
name: Open local file links from chat
overview: Route local file URIs through Aura’s workspace viewer rather than the system opener.
created_at: 2026-12-13T06:54:46Z
author: 8435866cc19fd107bf6aad88067df27ed91b6a8b0bf9482bb893fa4a14cbfac4
model: chatgpt/gpt-6.3-astra
machine: aura-rus931-8435
todos:
- id: parse
  content: Map local URIs to workspace links.
  status: pending
- id: test
  content: Test clicks and previews.
  status: pending
- id: ship
  content: Verify and ship.
  status: pending
---

# Open local file links from chat

Route local file URIs through Aura’s workspace viewer rather than the system opener.

## Todos

- [ ] Map local URIs to workspace links.
- [ ] Test clicks and previews.
- [ ] Verify and ship.

<!-- end of generated header: edit below -->

## Approach
Recognize bare and labeled file URIs before wrapping. Decode paths once and reuse workspace link handling, including media previews and selection gestures. Reject unsafe targets.
## Verification
Exercise wrapped clicks, punctuation, spaces, media and security boundaries, then run repository checks and submit to the queue.
