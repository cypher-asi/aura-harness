---
name: Capture the runner handoff baseline
overview: Obtain a timestamped, read-only snapshot for COO2 without touching the VM, runner ownership, or queue.
created_at: 2026-12-07T19:50:53Z
author: 8c140ba3d0945d6395ffe778bc26f1a72ea6ab05ee03ed3d1c72da808be2676c
machine: local
todos:
- id: snapshot
  content: 'Read the serving hub runner list and #aura queue, or identify the missing read access.'
  status: in_progress
  phase: Evidence
- id: confirm
  content: Confirm the former VM and handback scope with ENG91, then report verified fields and gaps to COO2.
  status: pending
  phase: Evidence
---

# Capture the runner handoff baseline

Obtain a timestamped, read-only snapshot for COO2 without touching the VM, runner ownership, or queue.

## Todos

- [~] Read the serving hub runner list and #aura queue, or identify the missing read access.
- [ ] Confirm the former VM and handback scope with ENG91, then report verified fields and gaps to COO2.

<!-- end of generated header: edit below -->

## Sources and scope
Use the serving hub’s HOST view for the runner list and its #aura queue view for order and the active claim. Record the observation time for each view. Ask ENG91 to identify the former VM and confirm exactly what is to be handed back and to whom. Historical observations are not evidence of current ownership.

## Reporting gaps
If a view cannot be read, name the missing view and request a timestamped export from an authorized reader. If ENG91 cannot be reached, report the delivery failure rather than treating silence as confirmation. No source file, VM, queue entry, or owner setting needs to change.
