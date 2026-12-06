---
name: Power menu keeps the panels' title bars
overview: The desktop hides a channel's MEMBERS, QUEUE, TASKS, INFO and HISTORY bar while the power menu is open. The menu is drawn straight into the cell grid, and the desktop drops any title bar whose cells are painted. The fix draws the power menu as an overlay popup, the same way the right-click menu is drawn, so the bar stays in place under it.
created_at: 2026-12-05T20:29:57Z
author: f1455da092f63b6387a13bda3889b138005337c3743ae236ea2a4e9efa5ec337
model: claude/claude-opus-5-5
machine: aura-rus485-f145
todos:
- id: start
  content: Start the task branch with git_start_task
  status: pending
- id: split-menu
  content: Split the power menu out of modals/power.rs render into render_menu and re-export it from modals
  status: pending
- id: overlay
  content: Draw the power menu as the frame's one popup in renderer/popups.rs and update the overlay, popups and modals docs
  status: pending
- id: tui-test
  content: Add the overlay regression test in app/power/tests.rs
  status: pending
- id: desktop-test
  content: Add the desktop test that the channel side bar keeps its tabs under the power menu and its entries still click
  status: pending
- id: gates
  content: Run fmt, clippy, the tests of both crates and check_file_size.sh
  status: pending
- id: ship
  content: Write the changelog fragment and ship with git_ship
  status: pending
---

# Power menu keeps the panels' title bars

The desktop hides a channel's MEMBERS, QUEUE, TASKS, INFO and HISTORY bar while the power menu is open. The menu is drawn straight into the cell grid, and the desktop drops any title bar whose cells are painted. The fix draws the power menu as an overlay popup, the same way the right-click menu is drawn, so the bar stays in place under it.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Split the power menu out of modals/power.rs render into render_menu and re-export it from modals
- [ ] Draw the power menu as the frame's one popup in renderer/popups.rs and update the overlay, popups and modals docs
- [ ] Add the overlay regression test in app/power/tests.rs
- [ ] Add the desktop test that the channel side bar keeps its tabs under the power menu and its entries still click
- [ ] Run fmt, clippy, the tests of both crates and check_file_size.sh
- [ ] Write the changelog fragment and ship with git_ship

<!-- end of generated header: edit below -->

## Root cause

The shutdown button in the desktop window's title bar calls `App::open_power_menu`. While the menu is open it counts as a modal (`ModalKind::Power`). `renderer/modals/power.rs` then draws it with `place_menu` and `render_menu` straight into the frame's cell grid, under the window's top-right corner, at grid rows 1 to 5. In the desktop the grid has no header row, so the right column's title bar is grid rows 0 and 1. In an open channel that bar is the side panel's: MEMBERS, QUEUE, TASKS, INFO and HISTORY. The menu's top border lands on row 1 of that bar.

The desktop builds its title bars in `chrome::Model::new` (`crates/surface/aura-desktop/src/chrome/mod.rs`). It keeps a bar only when `is_empty(bar, buffer)` holds, meaning nothing has painted any of the bar's cells. That check is there so a dialog's backdrop hides the chrome under it. The power menu's border paints cells inside the side bar, so the desktop drops the whole bar and every tab label on it. The bar comes back as soon as the menu closes. That is the "vanish for a while, then come back" the user saw. INFO and HISTORY sit at the bar's right end, under the menu itself, which is why the report names only MEMBERS, QUEUE and TASKS.

The right-click menu and the other popups don't have this problem. Since `right-click-menu-overlay-rus444`, they go into the frame's `Overlay` (`app/overlay.rs`, `renderer/popups.rs`). The desktop then decides which bars to keep from the frame with the popups lifted off (`paint::without_overlay`) and paints the popups over everything, title bars included. The power menu was never moved into that overlay. Reworking `Model::new` or caching tabs would only hide the symptom. The real fix is to draw this menu the way every other menu is drawn.

## The fix

All the code changes are in `crates/ui/aura-ui-terminal/src/renderer`.

- In `modals/power.rs`, split the Menu stage into its own `render_menu(frame, app, theme) -> Option<Rect>`, visible to `crate::renderer`. It places and draws the menu, records `app.set_power_area(Some(area))` and returns the area. `render` returns `None` for the Menu stage without drawing anything, so the dialogs (force quit's question, the stop, a failed check) stay modals with their backdrop as before.
- In `modals/mod.rs`, re-export it as `render_power_menu` for the sibling `popups` module.
- In `popups.rs`, a modal on top still hides every other popup. When the modal is the power menu, the menu becomes the frame's one popup. A new helper `power_menu(frame, app, theme) -> Overlay` returns `Overlay::default()` unless `app.power_stage()` is `PowerStage::Menu`. Otherwise it clones the buffer as `under`, draws the menu and returns `Overlay::new(&under, area)`. `render` then calls `app.set_overlay(power_menu(..))` in its modal branch.

`popups::render` runs before `modals::render_modal_layer` in `renderer::render`, so the power area is recorded before the modal layer runs. That layer leaves the area alone for the Menu stage. Clicks and keys don't change: `ModalKind::Power` still routes them to `power_key` and `power_mouse`. In the desktop, the pointer over an overlay cell already goes to the grid cell (`shell/pointer/overlay.rs`), and the chrome gets no hover there. A terminal sees no difference either: the popup is lifted off and put back the same frame.

Docs to bring in line: the module docs of `app/overlay.rs` (the popups list, and the invariant that none is drawn under a modal, except the power menu, which is the modal), `renderer/popups.rs`, `renderer/modals/mod.rs` and `renderer/modals/power.rs`.

## Regression tests

- `crates/ui/aura-ui-terminal/src/app/power/tests.rs`: with the menu open and drawn, `app.overlay().areas()` is exactly `[app.power.area]` and the screen still shows "Shut down". After Esc and a redraw the overlay is empty. A stop dialog (`/shutdown`) leaves the overlay empty.
- `crates/surface/aura-desktop/src/shell/pointer/tests/window.rs`: open a channel with `super::fold_motion::channel_stage(SidePanelTab::ChannelMembers, channel(0))` and read `stage.shell.chrome.bar_tabs(Pane::Side).0`. Its labels are not empty and start with MEMBERS, QUEUE and TASKS. Click `Hit::Power` and draw. The test asserts that the menu is open, that a popup area intersects the side pane's `bar` from `tui.pane_chrome()` (so the test really covers the overlap), and that the side bar's labels are unchanged. Without the fix this last check fails with an empty list. Then `support::click_on(&mut stage, "Force quit")` checks that picking an entry still works through the overlay: the overlay empties and the force-quit question is the modal.

## Gates and shipping

From `repos/aura-harness`, run these and quote the results in the report:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal power`
- `cargo test -p aura-desktop the_power`
- the full `cargo test` for both crates
- `bash scripts/check_file_size.sh`

Add `repos/aura-harness/changelog.d/shutdown-makes-members-queue-tasks-tabs-rus485.md`, with a Fixed entry and its cause in the style of `right-click-menu-overlay-rus444.md`. Then ship with `git_ship`. The change touches only the power menu's drawing and popups.rs, which keeps clear of RUS482, RUS478, RUS475 and RUS483's areas. If the queue reports a conflict, pull main and resolve it.

## Decisions

- The Stopping, Checking and build-check-failed dialogs keep their full-screen backdrop, which hides every bar on purpose, as every dialog's does. Only the menu was wrong to hide a bar, because it is a menu and not a dialog.
