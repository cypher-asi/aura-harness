---
name: 'Hand the live #aura queue back to this computer'
overview: Transfer the existing queue through the running Aura hub, not by starting another runner. Release the VM only after verifying the handback.
created_at: 2026-12-07T19:40:30Z
author: 2bc507ae390c57466e1dfe18eed59162d49e780d45545114ae94649094d17819
machine: local
todos:
- id: baseline
  content: Hold VM release with ENG90 and capture live queue and runner scope (release hold confirmed).
  status: in_progress
  phase: Handoff
- id: transfer
  content: Use the scoped supported handback or report the precise UI action.
  status: pending
  phase: Handoff
- id: verify
  content: Verify ownership, health and queue continuity before clearing VM release.
  status: pending
  phase: Handoff
---

# Hand the live #aura queue back to this computer

Transfer the existing queue through the running Aura hub, not by starting another runner. Release the VM only after verifying the handback.

## Todos

- [~] Hold VM release with ENG90 and capture live queue and runner scope (release hold confirmed).
- [ ] Use the scoped supported handback or report the precise UI action.
- [ ] Verify ownership, health and queue continuity before clearing VM release.

<!-- end of generated header: edit below -->

## Establish the handback scope
No repository files or checks need changing. Ask ENG90 to hold VM release. Record the live #aura queue entries, order, history, checks, target and lease owner using read-only status. Confirm the serving hub is on this computer. The terminal command `/cloud stop-runner` dispatches `HostAction::StopRunner`, which calls `stop_all()` in `repos/aura-harness/crates/surface/aura-app/src/event_loop/cloud/placement.rs`; do not invoke it if it would stop another queue outside scope.

## Transfer and verify
Use the running hub's supported control, or give the operator the exact terminal UI command if this session cannot invoke it. The cloud stop path requests lease handback before hibernation. If it cannot reach the runner, wait for confirmed lease expiry and local acquisition; neither a stop message nor a sleeping VM proves local ownership. Compare the live queue against the baseline, accounting for normal progress, and confirm local health and fencing before notifying ENG90. Do not start a VM, create a test entry, or touch the dirty shared checkout.
