---
name: Look up a restarted hub's machines in their own boxd region
overview: 'Confirmed bug: placements don''t record a machine''s region, so a restarted hub asks boxd in the currently configured region and a NotFound there wrongly brings the agent back locally. Record the region and route the lookup there.'
created_at: 2026-12-07T20:36:33Z
author: 821f85eeb0603ed5df201d9c6b4298a6de8397dd485eaf4b580cd6464e3edee8
model: claude/claude-opus-5-5
machine: aura-rus693-821f
todos:
- id: region-field
  content: Add PlacedAgent.region, set at placement, back-filled on adoption; update struct literals
  status: pending
- id: locate
  content: Add VmProvider::locate; implement for BoxdProvider and the fake (region-aware get)
  status: pending
- id: adopt
  content: Locate before lookup in adopt_placed, with home-region fallback for legacy records
  status: pending
- id: tests
  content: Tests for region change, legacy fallback, boxd locate
  status: pending
- id: docs
  content: Doc + changelog, fmt/clippy/test, ship
  status: pending
---

# Look up a restarted hub's machines in their own boxd region

Confirmed bug: placements don't record a machine's region, so a restarted hub asks boxd in the currently configured region and a NotFound there wrongly brings the agent back locally. Record the region and route the lookup there.

## Todos

- [ ] Add PlacedAgent.region, set at placement, back-filled on adoption; update struct literals
- [ ] Add VmProvider::locate; implement for BoxdProvider and the fake (region-aware get)
- [ ] Locate before lookup in adopt_placed, with home-region fallback for legacy records
- [ ] Tests for region change, legacy fallback, boxd locate
- [ ] Doc + changelog, fmt/clippy/test, ship

<!-- end of generated header: edit below -->

## Finding

`BoxdProvider` remembers each machine's region endpoint only in memory (`machine_endpoints`, filled by `get`/`list`/`create`). `PlacedAgent` in `placements.json` has no region. After a restart, `GetVm` for a placed machine goes to `create_endpoint()`, the region in the current `BOXD_REGION`. If that changed since the machine was made, boxd's regional cluster can answer NotFound, and with RUS688's change that NotFound is exactly what drops the placement. The bug is real.

## Fix

- `PlacedAgent` gets `region: Option<String>` (serde default, skipped when `None`; `Some("")` is boxd's home region). It is set at placement from the machine boxd made, and back-filled whenever a hub takes the machine back.
- `VmProvider` gets `fn locate(&self, machine, region)` with a no-op default. `BoxdProvider` records the region's endpoint for the machine, so `GetVm` and every later call go to the right region.
- `adopt_placed` locates the machine in its recorded region before looking it up. A legacy record (no region) that boxd reports missing in the configured region is also looked up in the home region before it counts as gone, when a region is configured: machines made before `BOXD_REGION` was set live there.
- The fake provider models regions for `get`: machines carry the region they were made in (forks: the parent's), and a lookup in another region answers not found, as boxd's regional clusters do.

## Tests

- Region changed between creation and restart, region recorded: the agent stays placed on the same machine.
- Legacy record, machine in the home region, region now set: found through the home fallback and its region back-filled.
- Machine really gone: still brought back here (existing test).
- `BoxdProvider::locate` routes to the region endpoint; serde of legacy placements.

## Docs

Record the design choice in the crate's cloud doc next to the restart/adoption section, plus a changelog entry.
