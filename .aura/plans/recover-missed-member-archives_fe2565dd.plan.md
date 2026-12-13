---
name: Recover missed member archives
overview: Keep handed-out completion evidence across restarts and retry through the existing guarded archive path.
created_at: 2026-12-13T06:42:50Z
author: 9cbc8e120c342390492d5dfb0405a1cb7a1806781843ad98b4355d007443c687
model: chatgpt/gpt-6.3-astra
machine: aura-rus930-9cbc
todos:
- id: trace
  content: Trace completion loss.
  status: pending
- id: fix
  content: Implement guarded recovery and regression tests.
  status: pending
- id: ship
  content: Check and submit.
  status: pending
---

# Recover missed member archives

Keep handed-out completion evidence across restarts and retry through the existing guarded archive path.

## Todos

- [ ] Trace completion loss.
- [ ] Implement guarded recovery and regression tests.
- [ ] Check and submit.

<!-- end of generated header: edit below -->

## Recovery
Trace queue outcomes, cloud settlement and saved inbox state. Recover only with positive completion evidence, never idleness alone. Preserve report, work, ownership and checkpoint checks.
## Verification
Exercise recovery and negative cases deterministically, run local Rust checks and submit via the merge queue.
