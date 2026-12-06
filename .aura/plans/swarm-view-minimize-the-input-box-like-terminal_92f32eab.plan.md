---
name: 'Swarm view: minimize the input box like TERMINAL'
overview: Make the chat panel's SWARM tab keep the input box away under the panel exactly as TERMINAL does, with the footer status line kept. Both tabs share one predicate in the terminal UI, and the desktop's existing box slide covers both.
created_at: 2026-12-05T22:26:12Z
author: 3ef8ca12ae96122570fbb781dab70017e7bc28c8e6672d514222a41c081f9b1d
model: claude/claude-opus-5-5
machine: aura-rus499-3ef8
todos:
- id: predicate
  content: Add ChatTab::minimizes_input and App::input_minimized/input_hidden; rebase terminal_inline on them
  status: pending
- id: layout
  content: Use input_minimized in chat_column_rows, input_slot; skip slash/mention popups while input_hidden
  status: pending
- id: keys
  content: 'Key gate on SWARM: Esc/Backspace/Enter/Delete restore, chars and paste restore and type, other input keys ignored, PageUp/Down scroll'
  status: pending
- id: desktop
  content: Desktop input_slide is_switch covers CHAT<->SWARM via minimizes_input; update docs
  status: pending
- id: tests
  content: Add renderer/tests/swarm_input.rs and desktop slide test for SWARM
  status: pending
- id: docs
  content: Module docs, STYLEGUIDE notes and changelog.d entry
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, crate tests, check_file_size.sh, then git_ship
  status: pending
---

# Swarm view: minimize the input box like TERMINAL

Make the chat panel's SWARM tab keep the input box away under the panel exactly as TERMINAL does, with the footer status line kept. Both tabs share one predicate in the terminal UI, and the desktop's existing box slide covers both.

## Todos

- [ ] Add ChatTab::minimizes_input and App::input_minimized/input_hidden; rebase terminal_inline on them
- [ ] Use input_minimized in chat_column_rows, input_slot; skip slash/mention popups while input_hidden
- [ ] Key gate on SWARM: Esc/Backspace/Enter/Delete restore, chars and paste restore and type, other input keys ignored, PageUp/Down scroll
- [ ] Desktop input_slide is_switch covers CHAT<->SWARM via minimizes_input; update docs
- [ ] Add renderer/tests/swarm_input.rs and desktop slide test for SWARM
- [ ] Module docs, STYLEGUIDE notes and changelog.d entry
- [ ] fmt, clippy -D warnings, crate tests, check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## How the terminal view does it today

The TERMINAL chat tab has no input box under the chat panel. `App::terminal_inline()` in `crates/ui/aura-ui-terminal/src/app/view_state.rs` is true on TERMINAL unless a view covers the body, a benchmark takes the centre, or the app is empty. That predicate drives the whole behaviour:

- `chat_column_rows` in `renderer/mod.rs` gives the input 0 rows, so the chat panel runs down to the footer. The footer and its status line (YOLO, model, effort, cost) stay where they were.
- `render_input_stack` skips the boxed `show_input`, and `renderer/chat_panel/terminal.rs` draws the prompt inline in the body instead.
- `renderer/input_slot.rs` reports no rule, and the desktop (`surface/aura-desktop/src/shell/input_slide.rs`) uses that to slide the box down behind the bottom border on the fold motion. It slides only when `is_switch` sees a CHAT and TERMINAL flip. Any other change just shows the new layout.
- The keys are in `app/keys/normal.rs`. `$` on an empty line enters TERMINAL. Esc, or Backspace on an empty line, goes back to CHAT and the box returns. A click on a tab, or Shift+Left/Right on an empty line, switches too.

SWARM (`ChatTab::Swarm`, `renderer/swarm/mod.rs`) takes the body through `render_other_tab`. Nothing hides the box there, so the full composer always sits under the tree.

## The change: one shared predicate

- Add `ChatTab::minimizes_input(self) -> bool` (const, `Terminal | Swarm`) in `app/chat_tabs/mod.rs`. It is the single place that says which tabs keep the box away, and both the terminal UI and the desktop read it.
- In `view_state.rs`, add `App::input_minimized()`. It is true when the tab minimizes the input, nothing covers the body (the same detail, bench and empty checks `terminal_inline` uses now), and, on SWARM only, the input does not hold a prompt's answer (`input_is_prompt_answer`). A login or key prompt therefore brings the box back instead of hiding what is being asked. `terminal_inline()` becomes `chat_tab() == Terminal && input_minimized()`, so its behaviour does not change.
- Add `App::input_hidden()`, meaning minimized with no inline prompt in its place (SWARM). The key gate and the popups use it.
- In `renderer/mod.rs`, `chat_column_rows` gives the input 0 rows when `input_minimized()`. `render_input_stack` still calls `show_input` when not inline. On SWARM that call gets a 0-row area, so it records no input area, no cursor, no hosted input and no buttons. Stale click areas are cleared, and the desktop gets no native box or IME.
- `renderer/input_slot.rs` uses `input_minimized()` for `rule: None`.
- In `renderer/popups.rs`, the slash and mention menus are not drawn while `input_hidden()`, because they would float over the tree with no box under them.

## Keys, clicks and focus on SWARM

These mirror TERMINAL. TERMINAL keeps its own behaviour.

- **Opening SWARM minimizes the box.** This happens every time, the same as TERMINAL, which always opens without its box. There is no separate minimized state to remember.
- **Esc goes back to CHAT and restores the box.** It sits in the same slot as the terminal's toggle in `prompt_overlay_key`, after the maximized to-do drawer's Esc, as on TERMINAL. Generalize `toggle_terminal_mode` into a "leave the minimized tab" step.
- **New early gate `hidden_input_key`.** It runs in `prompt_overlay_key` right after the pending confirmations and before the newline, menu and queue keys, and acts only while `input_hidden()`:
  - Backspace, Delete, Enter and the newline keys restore the box (show CHAT) and are used up. A hidden draft is never edited or sent unseen.
  - A printable character (no Ctrl, Alt or Super) and the paste key restore the box, then carry on, so the character or paste lands in the visible box. Focus goes back to the input. `$` on an empty line therefore still ends on TERMINAL, as before.
- **Other keys bound for the hidden input do nothing.** In `handle_normal_key`, just before `handle_chat_key`, keys that reach the hidden input (arrows, Home and End) are ignored. PageUp and PageDown are the exception: they still scroll SWARM through `scroll_up` and `scroll_down`. Shift+Left/Right on an empty line, the Alt shortcuts and the global shortcuts run earlier and are unchanged.
- **Clicks work as on TERMINAL.** A click on the CHAT tab brings the box back. Nothing new is clickable.
- **The draft is kept while hidden.** It shows again when the box returns, as a draft carries across CHAT and TERMINAL.

Write these choices in the module docs of `app/swarm/mod.rs` and `renderer/swarm/mod.rs`: SWARM always opens minimized, and Esc or typing restores the box.

## Desktop

`shell/input_slide.rs`: `is_switch` becomes "CHAT to or from a tab that `minimizes_input()`", so the box slides out to SWARM and back on the same `FoldMotion` as TERMINAL. Update its module doc and the `paint/input_slide.rs` doc wording. Everything else in the desktop follows from the terminal UI's layout and `input_slot`.

## Tests (each fails on the old code)

New `renderer/tests/swarm_input.rs` (add `mod swarm_input;` to `renderer/tests/mod.rs`), using `channel_app()` and the renderer test helpers:

- On CHAT the `├` divider and the `+  ` row are present. On SWARM there is no `├` at the chat border, the panel runs down to the row the box was on (`│`, then `└`), and the footer rows match CHAT's. `input_slot().rule` is `None` and `areas.input` has height 0.
- Esc on SWARM shows CHAT with the box back. Typing then fills the input and the cursor sits on the input row.
- A character typed on SWARM shows CHAT, the character is in the input, and the cursor is in the box.
- Enter, Backspace and Left on SWARM with a draft leave the draft untouched and send nothing. Enter and Backspace restore the box; Left does nothing.
- PageDown on SWARM still scrolls the tree.

Desktop, in `shell/pointer/tests/input_slide.rs`: add `a_channels_input_box_slides_out_to_swarm_and_back`, using `slides(Chat, Swarm)` and `slides(Swarm, Chat)` on `channel_stage()`. In `slides`, the direction becomes `to.minimizes_input()`.

## Docs and changelog

- `STYLEGUIDE.md`: in the **Terminal** bullet and the **Input box** bullet, note that SWARM keeps the box away too and the footer stays, and say what brings it back.
- `repos/aura-harness/changelog.d/swarm-view-minimize-input-box-like-termi-rus499.md` under `##### Changed`.

## Checks

From `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`, and `bash scripts/check_file_size.sh`. Then `git_ship`.

## Risks

- Existing tests may type on SWARM and expect the text in the box. The crate's tests will show this, and any such test gets updated to the new behaviour.
- Other members are editing `crates/ui` and the desktop (the zui move). The diff stays limited to the files named here, and the merge queue reports any conflicts.
