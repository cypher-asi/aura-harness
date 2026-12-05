---
name: Remove the window close box from the desktop title bar
overview: Drop the × close box from the desktop app's own title bar (the tab bar's window boxes), so its right end reads minimize, maximize, power with no gap, while OS close, keyboard quit and the power menu keep quitting the app.
created_at: 2026-12-04T17:48:53Z
author: a90b4471c1ba3603b3d54b22bdb8fb9043e583ef65ae81f85ef76c2835b3ff26
model: claude/claude-opus-5-5
machine: aura-rus371-a90b
todos:
- id: start
  content: Start the task branch with git_start_task
  status: pending
- id: tab-bar
  content: Remove Hit::Close and the close box from tab_bar.rs and tab_bar/quads.rs
  status: pending
- id: press
  content: Drop the close arm in shell/pointer/press.rs and reword shell/signals.rs
  status: pending
- id: tests
  content: Update tab_bar/tests.rs and shell/pointer/tests/window.rs
  status: pending
- id: changelog
  content: Add changelog.d/remove-top-right-x-icon-rus371.md
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, aura-desktop tests and the file-size script
  status: pending
- id: ship
  content: Ship through the merge queue and report to COO2
  status: pending
---

# Remove the window close box from the desktop title bar

Drop the × close box from the desktop app's own title bar (the tab bar's window boxes), so its right end reads minimize, maximize, power with no gap, while OS close, keyboard quit and the power menu keep quitting the app.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Remove Hit::Close and the close box from tab_bar.rs and tab_bar/quads.rs
- [ ] Drop the close arm in shell/pointer/press.rs and reword shell/signals.rs
- [ ] Update tab_bar/tests.rs and shell/pointer/tests/window.rs
- [ ] Add changelog.d/remove-top-right-x-icon-rus371.md
- [ ] Run fmt, clippy -D warnings, aura-desktop tests and the file-size script
- [ ] Ship through the merge queue and report to COO2

<!-- end of generated header: edit below -->

## Which x the user means

The desktop window is undecorated (`with_decorations(false)` in `shell/window/mod.rs`), so its title bar is the tab bar drawn in `crates/surface/aura-desktop/src/tab_bar.rs`. At its right end sit four window boxes, `CONTROLS = [Minimize, Maximize, Close, Power]`, and the third one draws an × (`cross` in `tab_bar/quads.rs`). A click on it pushes `Effect::Exit` (`shell/pointer/press.rs`). That box is always shown at the window's top right, so it is the one to remove.

The other × on screen is the panel bars' close box (`chrome::Hit::Close`, drawn by `chrome/quads.rs`). It only shows over a view that closes, such as a file shown over the chat, and it closes that view, not the app. It stays as it is, and so does the shared `cross` function, which it still uses.

## How quitting still works

Removing the box leaves several ways to quit, so no new path is needed:

- The OS close command (Alt+F4, the taskbar or dock, Cmd+Q on macOS) arrives as `WindowEvent::CloseRequested`, which already exits the event loop.
- The power box, now the right-most box, opens the power menu with Shut down, Restart and Force quit.
- Ctrl+C twice (or Ctrl+C while idle) and Ctrl+D in the window, and SIGINT/SIGTERM from the launching terminal (`shell/signals.rs`).

## Changes in aura-desktop

All under `repos/aura-harness/crates/surface/aura-desktop/src/`:

- `tab_bar.rs`: remove `Hit::Close`; make `CONTROLS` `[Minimize, Maximize, Power]` and `controls` a `[Rectangle; 3]`; update the test-only `rect` match to indices 0, 1, 2; reword the module doc so the right end lists minimize, maximize and power. The layout already packs the boxes from the right edge, so the hamburger, status and title just move one box right and no gap is left.
- `tab_bar/quads.rs`: in `controls_quads`, draw Minimize, Maximize and Power explicitly and drop the cross branch; update its doc comment. Keep `cross`, `CROSS` and `outline`, which `chrome/quads.rs` and `chrome/tabs/draw.rs` use.
- `shell/pointer/press.rs`: drop the `Hit::Close` arm and the "works a window box" wording that implied close.
- `shell/signals.rs`: reword "closes the window as its close button does" to say it closes the window as the system's close command does.

## Tests to update

- `tab_bar/tests.rs`: the layout test checks three controls with power last and right of maximize, flush with the right edge; the hit test checks indices 0 to 2; the crowded-bar test checks Maximize and Power; the rounded-hover test swaps `Hit::Close` for `Hit::Maximize`. Add an assertion that no point in the controls row hits anything but Minimize, Maximize or Power, which is implied by the enum no longer having Close.
- `shell/pointer/tests/window.rs`: drop the Close click from `the_tab_bar_moves_and_maximizes_the_window` and add a test that a `WindowEvent`-free path still exits, namely that Ctrl+D still yields `Effect::Exit` is already covered in `shell/keys.rs`, so instead assert the power box is now the right-most window box. `hovering_a_box_lights_it_and_asks_for_a_frame` hovers `Hit::Maximize` instead of `Hit::Close`.

## Changelog and checks

Add `repos/aura-harness/changelog.d/remove-top-right-x-icon-rus371.md` with a Removed entry: the desktop title bar's window close box, with quitting through the OS close command, the power menu or Ctrl+C/Ctrl+D. Then, from `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-desktop`, and `bash scripts/check_file_size.sh`, and ship with `git_ship`.

## Risks

RUS370 is working on header button spacing and may touch `tab_bar.rs` or `tab_bar/quads.rs`; the merge queue will flag a conflict, which is resolved by keeping their spacing and this removal together.
