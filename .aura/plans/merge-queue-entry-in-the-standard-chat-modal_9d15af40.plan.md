---
name: Merge queue entry in the standard chat modal
overview: 'Draw the QUEUE entry details (Dialog::MergeEntry) in the same box as the model picker: standard width, same frame and placement, same Esc, close-button and click-outside behaviour, in the terminal and the desktop. Then prove it with tests and update the docs.'
created_at: 2026-12-05T01:15:38Z
author: 16f39aae1128e5d3d39646d1f096afb842d84931d9bb2c028f1aac2edfcf1ebb
model: claude/claude-opus-5-5
machine: aura-rus423-16f3
todos:
- id: start
  content: git_start_task for the merge queue entry standard modal
  status: pending
- id: render
  content: Use the standard Modal width in renderer/modals/merge_entry.rs and fix its and entry_modal.rs docs
  status: pending
- id: tui-tests
  content: 'Terminal tests: entry frame matches the model picker''s and is not full screen; click outside closes'
  status: pending
- id: desktop-tests
  content: 'Desktop queue_details test: standard-width centred box, click outside closes'
  status: pending
- id: docs
  content: Update docs/design-system.md and STYLEGUIDE.md QUEUE Entry details; add changelog fragment
  status: pending
- id: checks
  content: fmt, clippy, check_file_size, aura-ui-terminal and aura-desktop tests
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Merge queue entry in the standard chat modal

Draw the QUEUE entry details (Dialog::MergeEntry) in the same box as the model picker: standard width, same frame and placement, same Esc, close-button and click-outside behaviour, in the terminal and the desktop. Then prove it with tests and update the docs.

## Todos

- [ ] git_start_task for the merge queue entry standard modal
- [ ] Use the standard Modal width in renderer/modals/merge_entry.rs and fix its and entry_modal.rs docs
- [ ] Terminal tests: entry frame matches the model picker's and is not full screen; click outside closes
- [ ] Desktop queue_details test: standard-width centred box, click outside closes
- [ ] Update docs/design-system.md and STYLEGUIDE.md QUEUE Entry details; add changelog fragment
- [ ] fmt, clippy, check_file_size, aura-ui-terminal and aura-desktop tests
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How it works today

The entry details (the `MERGE Q1073` box) are already a dialog, `Dialog::MergeEntry`, and every way of opening it goes through `follow_queue_link` to `open_entry_modal` in `crates/ui/aura-ui-terminal/src/app/apps/channels/entry_modal.rs`. That covers the QUEUE tab, a queue link in chat and a merge over the chat. It is drawn by `renderer/modals/merge_entry.rs` through the shared `Modal` widget (`crates/ui/aura-ui-widgets/src/components/modal/`), as the model picker is. Esc, a press off the box and the close button are handled in `app/modal.rs`, the same code every dialog uses.

The one thing that sets it apart in code is its size. It asks for `Modal::width(WIDE_WIDTH)`, 72 columns, the size meant for dialogs that list paths. The model picker uses the default `STANDARD_WIDTH`, 64 columns. That wider box, holding the long branch names on one line, is what makes it look like a separate full-size view rather than a chat modal. No dialog has an open or close animation in either front end. Every dialog appears and goes in the same frame, so sharing the dialog path already gives it the model picker's transition.

The desktop draws dialogs on the grid through the same TUI code (`surface/aura-desktop/src/chat/mod.rs`: "menus and dialogs stay on the grid"). A change in the renderer therefore reaches both front ends.

## The change

- In `renderer/modals/merge_entry.rs`, drop `.width(WIDE_WIDTH)` so the box is `Modal::new(title, theme)` at the standard width, with the same frame, title placement and centring as the model picker. Keep `.closable(...)`, `with_notice`, the scrollbar, the link marks and the selection highlight exactly as they are. Long values already wrap (`Info::wrap_values`), so nothing is cut, and every fact, Open branch/Open PR and Live run stay.
- Update the doc comments that call it wide or "over the screen": the module docs of `renderer/modals/merge_entry.rs` and `app/apps/channels/entry_modal.rs`, plus the `follow_queue_link` doc if needed. They should say it is the standard dialog, the model picker's box.
- Leave the `Modal` widget, `app/modal.rs` and the model picker alone. That keeps this change clear of RUS421's work on the model picker, RUS408's work on QUEUE selection and RUS422's work on the chat highlight.

## Decisions

- **Standard modal means the model picker's `Modal`.** It is centred where every dialog is centred, at `STANDARD_WIDTH`, with a close button on its border. The plan dialog keeps its wide box. Only the entry details were asked for.
- **The close button stays.** The assignment lists it as part of the standard frame, and the entry already has one. Esc and a click outside close the box, as they do for every dialog.
- **No new animation.** No dialog animates today, so "the same animation" means the same instant open and close through the shared dialog path.

## Tests

Terminal, in `crates/ui/aura-ui-terminal/src/renderer/tests/channel_queue_details.rs` (229 lines, room left):
- Add a test that opens the entry from its branch on a 140 by 70 screen and reads `app.modal_area()`. The frame must be `STANDARD_WIDTH` wide and much narrower and shorter than the screen, so it is not full screen. It must also share its left and right edges with the model picker's frame on the same screen. Open the model picker through `/model` or the same path `app/slash/account.rs` uses.
- Add a test that a press outside the frame closes the entry and clears `entry_modal_id()`, as it does for the model picker. Esc and the X are already tested there.
- Check the existing modal tests still pass: `app/tests/modals.rs` (a press off any dialog) and `app/tests/wheel_every_list/entry_modal.rs`.

Desktop, in `crates/surface/aura-desktop/src/shell/pointer/tests/queue_details.rs`:
- Extend the existing test, or add one, so that a click on the branch opens a box whose border row, read from `stage.shell.shown_row`, spans standard-width cells centred on the grid, not the whole window.
- In the same test, show that a click outside the box (`click_over_lists` at a grid corner) closes it: `MERGE Q8` is gone.

## Docs and changelog

- In `docs/design-system.md`, around line 458, change "the plan dialog's frame: centred, closable" to say the entry opens in the standard dialog, the model picker's box at `STANDARD_WIDTH` with a close button. Esc, the X and a press outside close it.
- In `crates/ui/aura-ui-terminal/STYLEGUIDE.md`, QUEUE section, Entry details (around line 857), replace "wide, centred" with the standard dialog's description in the same terms.
- Add `repos/aura-harness/changelog.d/merge-queue-entry-in-standard-chat-modal-rus423.md` with a `##### Changed` entry.

## Checks

Run these from `repos/aura-harness`: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `bash scripts/check_file_size.sh`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`. Then call `git_ship`. No dependencies change, so hakari is not needed.
