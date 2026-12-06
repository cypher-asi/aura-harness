---
name: Model name in status line opens picker
overview: Make the model name in the status line under the chat input a text button. It lights on hover, shows a hand cursor on the desktop, and opens the existing model picker (`Dialog::ModelSelector`) for the chat on screen. Effort, CM and the stats stay plain text, and YOLO keeps the button it already has.
created_at: 2026-12-05T01:01:33Z
author: dfb06bb1b936e97f748d7ef13c8746061da296b44faf843db550a02a07a98c42
model: claude/claude-opus-5-5
machine: aura-rus421-dfb0
todos:
- id: base
  content: Merge RUS406's branch into this branch if it hasn't landed on main
  status: pending
- id: render
  content: Add the generic footer text button in hud/buttons.rs and draw the model name as one
  status: pending
- id: app
  content: Add the model_button area, hover target and click in app/model_button.rs, and wire mouse.rs
  status: pending
- id: desktop
  content: Give the desktop a hand cursor over the model name in cursor.rs
  status: pending
- id: tests
  content: Add terminal tests (hover, channel and member clicks, inert rest) and a desktop cursor test
  status: pending
- id: docs
  content: Update design-system.md and STYLEGUIDE.md, and add the changelog fragment
  status: pending
- id: ship
  content: Run fmt, clippy, tests and the size check, then git_ship
  status: pending
---

# Model name in status line opens picker

Make the model name in the status line under the chat input a text button. It lights on hover, shows a hand cursor on the desktop, and opens the existing model picker (`Dialog::ModelSelector`) for the chat on screen. Effort, CM and the stats stay plain text, and YOLO keeps the button it already has.

## Todos

- [ ] Merge RUS406's branch into this branch if it hasn't landed on main
- [ ] Add the generic footer text button in hud/buttons.rs and draw the model name as one
- [ ] Add the model_button area, hover target and click in app/model_button.rs, and wire mouse.rs
- [ ] Give the desktop a hand cursor over the model name in cursor.rs
- [ ] Add terminal tests (hover, channel and member clicks, inert rest) and a desktop cursor test
- [ ] Update design-system.md and STYLEGUIDE.md, and add the changelog fragment
- [ ] Run fmt, clippy, tests and the size check, then git_ship

<!-- end of generated header: edit below -->

## Where this starts

RUS406's branch `aura/move-cm-to-the-input-status-line-rus406` moves the model, effort and CM into the footer that `render_footer` draws in `crates/ui/aura-ui-terminal/src/renderer/hud/mod.rs`. It is still in the queue and not on main. Before building, I will check `origin/main`. If it hasn't landed by then, I will merge `origin/aura/move-cm-to-the-input-status-line-rus406` into this branch first. `git_ship` pulls main later, so the merge folds cleanly once theirs lands.

The channel's chat and a member's chat share this one footer, and so do the terminal and the desktop. The desktop paints the grid's cells and lights any cell marked as a text button with its rounded hover fill (`paint/brush/buttons.rs`). So one change in the terminal UI covers all four places. The only extra on the desktop is the cursor.

The footer already has one text button to copy: the approval level (YOLO). It works through `approval_button` in `hud/mod.rs`, `areas.approval_button`, `HoverTarget::ApprovalButton` and `click_approval_button` in `app/dropdown.rs`. The model picker modal already exists: `App::open_model_selector` in `app/slash/account.rs`, which is what `/model` opens. Picking a model there calls `choose_model`, which sends `UiEvent::SelectModel` for the active agent. The label then updates when the kernel sends back `SetModels`. Reusing it means the status line updates the same way it does today.

## Phase 1: Draw the model name as a button

In `renderer/hud/`, move `approval_button` into a new `hud/buttons.rs` and turn it into a general text-button helper. It takes the row, the placed columns, the label and whether the button is lit. It pads the label by a column on each side (`padded_button`) and marks the cells as a small `Button`. While lit, it applies the design system's `button_hover` (`design::button_hover`: `list_primary` on `surface_hover`). It returns the rect it drew, or nothing.

`footer_parts` returns the indexes of both the approval part and the model part, as a small struct instead of a bare `usize`. `render_footer` then records both areas:

- The approval button is unchanged: the same label and the same fill.
- The model button's label is the text of `model_indicator_spans` (for example `Sonnet 4.6`, or `GATE`). It is lit by `App::hovers_model_button()` and recorded with `set_model_button_area`. When the part is dropped for lack of room, or no model is reported yet, the area is `None`.

Effort, CM, alerts and stats keep plain spans with no mark and no area, so nothing changes for them.

## Phase 2: Hover and click in the App

Add `PanelAreas::model_button` in `app/panel_areas.rs` and `HoverTarget::ModelButton` in `app/hit_targets.rs`. Then add a new module, `app/model_button.rs`, which holds:

- `set_model_button_area`, `on_model_button`, and a public `hovers_model_button()` that both the renderer and the desktop read.
- `click_model_button(mouse)`: a left press on the area while the app is `Idle` or `Processing` calls `open_model_selector()`.
- `footer_button_at(column, row)`, which returns the approval or model hover target, and `click_footer_button(mouse)`, which tries the approval button and then the model button.

`app/mouse.rs` is at 499 lines. Its two call sites swap one for one, so it stays under 500:

- In `mouse_taken_first`, `click_approval_button(mouse)` becomes `click_footer_button(mouse)`.
- In `hovered_button`, the `on_approval_button` block becomes `if let Some(target) = self.footer_button_at(column, row)`.

## Phase 3: Desktop cursor

In `crates/surface/aura-desktop/src/shell/pointer/cursor.rs`, add `|| self.tabs.front().tui.hovers_model_button()` to the condition that already gives `CursorIcon::Pointer` for links and tabs. The hover fill needs no desktop code, because the text-button mark brings the rounded fill.

## Tests

The terminal tests go in a new `src/renderer/tests/footer_model_button.rs`, registered in `renderer/tests/mod.rs`. They reuse `channels_app_with_events` and `worker_chat_app` from `channel_member_chat.rs`, made `pub(super)` where needed. They set up two models, Claude Sonnet 4.6 (current) and Claude Opus, served by a Claude Max plan:

- **Hover:** moving the pointer onto the model name sets `HoverTarget::ModelButton`. The padded label's cells, and only those, take `surface_hover` with a `list_primary` label. With host icons on, those columns carry one text-button mark, `" Sonnet 4.6 "`. Moving off clears it.
- **Channel chat:** clicking the name opens `Dialog::ModelSelector`. Picking Opus with the keys sends `UiEvent::SelectModel` on the event channel. After `SetModels` with the new current model, the footer reads `Opus … · high · CM`.
- **Member chat:** the same click in WK7's chat opens the picker, and the pick is sent while WK7 is the active agent.
- **The rest stays inert:** pointing at `high`, `CM` and a stat (`% cached`, from `CallStats`) sets no footer hover target and adds no fill. Clicking them opens no dialog and no menu. YOLO still opens its approval dropdown, not the picker.

The desktop test goes in a new `src/shell/pointer/tests/status_model.rs`. With the models set as in `window.rs`, it points at the model name (`cell_point`, `row_of`) and gets `CursorIcon::Pointer`, and over `CM` gets `CursorIcon::Default`. A press then opens `Dialog::ModelSelector` in the front tab's TUI.

## Docs and changelog

- `docs/design-system.md`: next to the approval-level bullet, add one saying the model name is a text button that is lit with `button_hover`, takes the desktop hand cursor, and opens the model picker. Effort, the slug, alerts and stats stay plain text.
- `crates/ui/aura-ui-terminal/STYLEGUIDE.md`: in the **Footer** bullet, say the model lights like the placement switch (a `surface_hover` fill one column past each side) and that a click opens the model selector.
- `repos/aura-harness/changelog.d/model-name-in-status-line-opens-picker-rus421.md`: add a short "Added" entry.

## Decisions

- **Hover style:** the design system's `button_hover` over the label plus one column on each side. That is how STYLEGUIDE lights clickable footer text in the terminal, and the desktop rounds it like every text button.
- **Lit only under the pointer:** the picker is a modal, so lighting the button while it is open would not be seen.
- **YOLO is left alone:** it was already a button that opens the approval dropdown before this work, and the brief says the rest of the line doesn't change. So it gets no hand cursor here. I'll flag that in the report.
- **Gate:** the name reads `GATE` and opens the same picker.

## Checks

Run `cargo fmt`, then `cargo clippy --workspace --all-targets -- -D warnings`, then `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop` from `repos/aura-harness`. Finish with `bash scripts/check_file_size.sh`.
