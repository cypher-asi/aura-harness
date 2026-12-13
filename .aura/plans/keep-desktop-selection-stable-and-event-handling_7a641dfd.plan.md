---
name: Keep desktop selection stable and event handling responsive
overview: Reproduce selection changes and long handlers independently using disposable agent workloads. Fix verified paths and measure the same workloads after changes.
created_at: 2026-12-13T07:31:38Z
author: e799b910b1a33620538cdb30311e61a5d3108d7ccea292b8131e8f69ae671c4a
model: chatgpt/gpt-6.3-astra
machine: aura-rus935-e799
todos:
- id: selection
  content: Reproduce and fix background selection and input routing.
  status: pending
- id: latency
  content: Measure and reduce event loop stalls under disposable load.
  status: pending
- id: ship
  content: Verify integrated behavior and ship.
  status: pending
---

# Keep desktop selection stable and event handling responsive

Reproduce selection changes and long handlers independently using disposable agent workloads. Fix verified paths and measure the same workloads after changes.

## Todos

- [ ] Reproduce and fix background selection and input routing.
- [ ] Measure and reduce event loop stalls under disposable load.
- [ ] Verify integrated behavior and ship.

<!-- end of generated header: edit below -->

## Investigation
Trace desktop focus and send paths across delayed background events. Time inbox and maintenance handlers without touching live data, coordinating with RUS934 on messaging.
## Verification
Exercise deliberate navigation, input destinations and ordered delivery during bursts. Record reproduction commands and measurements, run crate tests and lint, and submit to the merge queue.
