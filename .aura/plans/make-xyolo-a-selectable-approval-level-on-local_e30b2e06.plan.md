---
name: Make XYOLO a selectable approval level on local and cloud agents
overview: XYOLO is today a dead, informational row in the approval dropdown, and on a cloud (VM) agent every approval switch fails because there is no local kernel. Make XYOLO a real approval level (nothing asks, commands unconfined) and let approval switches on cloud agents be recorded.
created_at: 2026-12-09T00:36:57Z
author: 29576104f375fdffa24c06107a390072dce4bd76feab5d3b128b5941286dfaa4
model: claude/claude-opus-5-5
machine: aura-eng135-2957
todos:
- id: core
  content: Add ApprovalLevel::Xyolo with name, description, parse, tests
  status: pending
- id: app
  content: 'aura-app: xyolo policy defaults, warning, cloud approval switch without a kernel, tests'
  status: pending
- id: ui
  content: Terminal dropdown row selectable, labels, tests and snapshots
  status: pending
- id: docs
  content: docs/cli.md and changelog entry
  status: pending
- id: checks
  content: fmt, clippy -D warnings, tests, file-size; ship
  status: pending
---

# Make XYOLO a selectable approval level on local and cloud agents

XYOLO is today a dead, informational row in the approval dropdown, and on a cloud (VM) agent every approval switch fails because there is no local kernel. Make XYOLO a real approval level (nothing asks, commands unconfined) and let approval switches on cloud agents be recorded.

## Todos

- [ ] Add ApprovalLevel::Xyolo with name, description, parse, tests
- [ ] aura-app: xyolo policy defaults, warning, cloud approval switch without a kernel, tests
- [ ] Terminal dropdown row selectable, labels, tests and snapshots
- [ ] docs/cli.md and changelog entry
- [ ] fmt, clippy -D warnings, tests, file-size; ship

<!-- end of generated header: edit below -->

## What blocks it today

- `aura-ui-terminal/src/app/dropdown.rs` lists XYOLO as a `None` row: picking it does nothing, on any placement. `ApprovalLevel` has no XYOLO variant and a test asserts `xyolo` is refused by `/approval` and serde.
- `event_loop/modes.rs::set_permissions` needs `state.kernel_for(agent)`, which is `None` for a cloud agent (its writer is its VM's kernel), so on a VM every approval pick ends in "No open session to change the mode of".

## Changes

- `aura-core-modes`: add `ApprovalLevel::Xyolo` (`xyolo`, also `host`/`unconfined` aliases): nothing asks and commands are not confined to the folder. Not in the Shift+Tab cycle, so it is only ever an explicit choice.
- `aura-app` modes: `xyolo` gives full-access user defaults even where Landlock is unavailable; `confines_writes()` is false so the kernel runs commands unconfined. Switching to it shows a warning saying what it allows.
- Cloud agents: a switch with no local kernel is recorded in the hub (as leaving plan mode already is for cloud agents) and announced, so the pick sticks and carries back when the agent returns. A cloud machine already runs its tools without asking and unconfined, which is XYOLO; other levels show a note that they apply once the agent is back on this machine.
- UI: the dropdown row becomes a real `XYOLO` choice; labels, hud and tests updated.
- Docs (`docs/cli.md`) and a changelog entry. Scoped headless `--xyolo-root` stays as it is.

## Decisions

- Cloud YOLO is not changed to confine commands on the VM: that would newly restrict every existing cloud agent. Recorded only.
- The CLI `--approval` flag is unchanged; `/approval xyolo`, the dropdown and `AURA_TUI_APPROVAL=xyolo` select it.
