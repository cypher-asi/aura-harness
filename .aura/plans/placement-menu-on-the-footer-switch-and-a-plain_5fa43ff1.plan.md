---
name: Placement menu on the footer switch and a plain "Working" status
overview: Clicking the footer's local/cloud switch opens the app's standard context menu with "Run on this machine" and "Run in the cloud", which move the agent through the existing SetPlacement path; a cloud turn's status reads "Working" instead of "Working in the cloud".
created_at: 2026-12-04T15:26:43Z
author: d219d4f22c59780f04409ca3fc78586dd8f199720a3299b80994a0f3fb30af96
model: claude/claude-opus-5-5
machine: aura-rus358-d219
todos:
- id: menu-items
  content: Add MenuTarget::Placement, RunLocal/RunCloud items, labels and menu_detail
  status: pending
- id: open-menu
  content: Open the placement menu from the switch click and run the picked item via request_placement
  status: pending
- id: renderer
  content: Render menu rows with their detail in renderer/context_menu.rs
  status: pending
- id: working-label
  content: Change WORKING to "Working" and use it in follow.rs and tests
  status: pending
- id: tests
  content: Add/update tests in host_tab/tests.rs, placement_switch.rs and forward_tests.rs
  status: pending
- id: docs
  content: Update host_tab docs, STYLEGUIDE and add changelog entry
  status: pending
- id: verify-ship
  content: Run fmt, clippy, tests and check_file_size.sh, then git_ship
  status: pending
---

# Placement menu on the footer switch and a plain "Working" status

Clicking the footer's local/cloud switch opens the app's standard context menu with "Run on this machine" and "Run in the cloud", which move the agent through the existing SetPlacement path; a cloud turn's status reads "Working" instead of "Working in the cloud".

## Todos

- [ ] Add MenuTarget::Placement, RunLocal/RunCloud items, labels and menu_detail
- [ ] Open the placement menu from the switch click and run the picked item via request_placement
- [ ] Render menu rows with their detail in renderer/context_menu.rs
- [ ] Change WORKING to "Working" and use it in follow.rs and tests
- [ ] Add/update tests in host_tab/tests.rs, placement_switch.rs and forward_tests.rs
- [ ] Update host_tab docs, STYLEGUIDE and add changelog entry
- [ ] Run fmt, clippy, tests and check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The bottom-right indicator is the footer's placement switch in `crates/ui/aura-ui-terminal/src/app/host_tab/switch.rs`. A left press on it (`click_placement_switch`, called from `mouse_taken_first` in `app/mouse.rs`) flips the agent on screen straight to the other placement through `request_placement`, which sends `UiEvent::SetPlacement` and shows `◐ moving to cloud` until the app answers. `/cloud` and `/local` use the same path. On the app side `handle_set_placement` in `crates/surface/aura-app/src/event_loop/cloud/placement.rs` places or recalls that one agent. The desktop window draws the terminal UI's cells, so a menu drawn there shows on the desktop too.

The app already has one standard menu: `ContextMenu` with `MenuTarget` and `MenuItem` in `app/context_menu/`, drawn by `renderer/context_menu.rs` through `components::menu` (opens below the click, or above it when there is no room, as on the footer row). The placement menu uses it rather than drawing a box of its own, so it looks like every other menu, and the member building the shared context menu works on the same component.

The "working in cloud" text is the status a cloud turn sends once its machine takes the turn: `WORKING = "Working in the cloud"` in `crates/engine/aura-engine-cloud/src/hub/turn.rs`, plus the same literal in `hub/follow.rs` after a reattach. `forward.rs` shows it as the footer status.

## Change 1: the switch opens a menu

- Add `MenuTarget::Placement(String)` (the agent on screen, by id) and `MenuItem::RunLocal` / `MenuItem::RunCloud` in `app/context_menu/mod.rs`, labelled "Run on this machine" and "Run in the cloud" in `menu_label` (`open.rs`).
- Add `App::menu_detail(menu, item)` in `open.rs`: `"  current"` beside the item for where the agent runs now, empty otherwise. `renderer/context_menu.rs` builds non-submenu rows with `MenuRow::with_detail(label, detail)`, which reads the same as `MenuRow::new` when the detail is empty, so no other menu changes.
- In a new `app/host_tab/menu.rs`, `open_placement_menu` opens the menu anchored at the switch's left cell, with the other placement highlighted so Enter moves the agent. When the switch shows a move under way or another user's agent, or the app is not Idle/Processing (where the menu is not drawn), the click keeps today's behavior of calling `request_placement`, which only says why nothing happens.
- `click_placement_switch` now calls `open_placement_menu` instead of flipping. A second click on the switch while the menu is open already goes to `context_menu_mouse`, which closes it.
- `run_context_menu_item` (`context_menu/run.rs`) routes `MenuTarget::Placement(id)` to `run_placement_item`, which calls the existing `request_placement` with the picked placement when `id` is still the agent on screen. Picking the current placement gives the existing "already runs" notice; a busy agent gets the existing "working; stop it or wait" notice.
- Update the docs: the module comment of `host_tab/mod.rs`, the `click_placement_switch` doc, and the "Placement switch" entry in `crates/ui/aura-ui-terminal/STYLEGUIDE.md`.

No new app-side path is needed: the menu ends in the same `UiEvent::SetPlacement` the switch, `/cloud` and `/local` send.

## Change 2: the status says "Working"

- Change `WORKING` in `hub/turn.rs` to `"Working"`, capitalized like the footer's other statuses (`Ready`, `Cancelled`), and use the constant in `hub/follow.rs` instead of the literal.
- Point the tests that match the literal (`aura-app` `cloud/hub_e2e_tests/restart.rs`, `turn_input.rs`, `event_loop/tests/cloud_waiting.rs`) at `crate::cloud::hub::WORKING`.

## Tests

- `app/host_tab/tests.rs`: a click on the switch opens the placement menu (target, both items, the other placement highlighted) and sends nothing; picking "Run in the cloud" sends `SetPlacement { Cloud }` and shows the move; a cloud agent picking "Run on this machine" sends `SetPlacement { Local }`; the current item carries the "current" detail; a second click closes the menu; a moving or foreign agent's switch opens no menu. Update the two existing click tests to go through the menu.
- `renderer/tests/placement_switch.rs`: click the switch, find "Run in the cloud" on screen, click it, and the move shows and turns as before.
- `aura-app` `event_loop/cloud/tests/forward_tests.rs`: forwarding `RemoteEvent::Status(WORKING)` sets the footer status to exactly "Working".

## Shipping

Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-engine-cloud` and `cargo test -p aura-app` from `repos/aura-harness`, plus `bash scripts/check_file_size.sh`. Write `repos/aura-harness/changelog.d/local-cloud-location-menu-and-working-la-rus358.md` and ship with `git_ship`.

## What switching does to running members

Switching moves only the agent on screen. The app refuses to move it while it works, and sets its project's remembered default placement. Channel members and other agents that are already running stay where they are. This goes in the report.
