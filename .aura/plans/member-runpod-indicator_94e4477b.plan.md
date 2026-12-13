---
name: Member RunPod indicator
overview: Track member-associated pod lifecycle independently of render activity and show a hosted chip alongside placement.
created_at: 2026-12-13T07:04:27Z
author: 7cb2a807cff9756a0aaaa3541adc59070603c12a327f1ca92b93d58bce704179
model: chatgpt/gpt-6.3-astra
machine: aura-rus932-7cb2
todos:
- id: state
  content: Connect member lifecycle state.
  status: pending
- id: icon
  content: Add chip, placement and tooltip.
  status: pending
- id: test
  content: Test offline and ship.
  status: pending
---

# Member RunPod indicator

Track member-associated pod lifecycle independently of render activity and show a hosted chip alongside placement.

## Todos

- [ ] Connect member lifecycle state.
- [ ] Add chip, placement and tooltip.
- [ ] Test offline and ship.

<!-- end of generated header: edit below -->

## Association
Use successful structured RunPod tool outcomes keyed by member and pod ID. Account reads must never confer ownership.
## Presentation
Reuse sidebar placement layout and hosted icons, with a GPU-aware hover target. Exercise transitions and layout offline.
