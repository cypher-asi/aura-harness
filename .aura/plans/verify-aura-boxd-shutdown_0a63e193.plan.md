---
name: 'Verify #aura Boxd shutdown'
overview: Check live inventory and task placement before releasing any machine. No code or shared-checkout changes are needed.
created_at: 2026-12-07T19:39:42Z
author: 9c01264f42997b14edf0e2bb2e062459163b095b80effc05f79f2e142fd7eb09
machine: local
todos:
- id: inventory
  content: Identify owned active and kept VMs from live inventory. Coordinator inventory requested; roster is not a provider list.
  status: in_progress
  phase: Verification
- id: handoff
  content: Verify work preservation, local placement and ENG91’s queue handoff. ENG91 has been asked for clearance.
  status: pending
  phase: Verification
- id: release
  content: Release only cleared VMs and verify the resulting inventory.
  status: pending
  phase: Shutdown
---

# Verify #aura Boxd shutdown

Check live inventory and task placement before releasing any machine. No code or shared-checkout changes are needed.

## Todos

- [~] Identify owned active and kept VMs from live inventory. Coordinator inventory requested; roster is not a provider list.
- [ ] Verify work preservation, local placement and ENG91’s queue handoff. ENG91 has been asked for clearance.
- [ ] Release only cleared VMs and verify the resulting inventory.

<!-- end of generated header: edit below -->

## Evidence before release
Use the supported Boxd inventory and match each machine, including kept machines, to #aura by owner ID. Use the coordinator’s `cloud_status` and `recover_work` views if this session cannot query them directly. Treat an unavailable inventory or unknown owner as a blocker, not proof of shutdown.

## Handoff and confirmation
Check each active assignment’s actual execution host. Preserve and verify unsaved work before releasing an idle machine, and wait for ENG91 to confirm local queue ownership before releasing the old runner. Re-list inventory after release. Report any unknown state separately from confirmed shutdowns.
