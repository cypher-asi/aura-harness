---
name: Scrollbar thumbs easy to grab and drag everywhere
overview: Build on the shared panel scrollbar grab (queued as aura/panel-scrollbars-drag-rus412) so every scrollbar the user sees, the dialogs' and the TO-DO drawer's included, grabs from a hit area wider than the thumb. Once grabbed, the drag follows the pointer anywhere until release, never selects or clicks underneath, and lights the thumb on hover and press with existing theme colours.
created_at: 2026-12-05T01:39:09Z
author: 9d5d6137d0e4068fa1ad1efe635ab43ed843f5af6caf3c706d9c6e69693c4eed
model: claude/claude-opus-5-5
machine: aura-rus412-9d5d
todos:
- id: held-first
  content: Route Drag/Up to a held scrollbar before every other handler, modal included.
  status: pending
- id: modal-bars
  content: ModalArea.scrollbar; record ScrollTarget::Modal; drag sets help_scroll or picker scroll; modal_mouse grabs only its own bar.
  status: pending
- id: todo-bar
  content: Draw and record the TO-DO drawer's scrollbar by entries; drag sets history_scroll.
  status: pending
- id: thumb-look
  content: Track hovered/held bar in App and PointerLook; recolour thumb cells muted/text/primary; desktop clears hover entering native chat.
  status: pending
- id: tests
  content: 'Tests: hit area, drag outside the bar, grab offset, track click, dialogs, drawer, look, desktop drag outside.'
  status: pending
- id: docs-ship
  content: STYLEGUIDE, changelog fragment, fmt/clippy/tests/file size, git_ship.
  status: pending
---

# Scrollbar thumbs easy to grab and drag everywhere

Build on the shared panel scrollbar grab (queued as aura/panel-scrollbars-drag-rus412) so every scrollbar the user sees, the dialogs' and the TO-DO drawer's included, grabs from a hit area wider than the thumb. Once grabbed, the drag follows the pointer anywhere until release, never selects or clicks underneath, and lights the thumb on hover and press with existing theme colours.

## Todos

- [ ] Route Drag/Up to a held scrollbar before every other handler, modal included.
- [ ] ModalArea.scrollbar; record ScrollTarget::Modal; drag sets help_scroll or picker scroll; modal_mouse grabs only its own bar.
- [ ] Draw and record the TO-DO drawer's scrollbar by entries; drag sets history_scroll.
- [ ] Track hovered/held bar in App and PointerLook; recolour thumb cells muted/text/primary; desktop clears hover entering native chat.
- [ ] Tests: hit area, drag outside the bar, grab offset, track click, dialogs, drawer, look, desktop drag outside.
- [ ] STYLEGUIDE, changelog fragment, fmt/clippy/tests/file size, git_ship.

<!-- end of generated header: edit below -->

## Root cause

The scrollbar thumb is hard to grab and drag for three separate reasons.

- **Only the chat's scrollbar took the pointer.** The side panels drew a scrollbar but never registered it, so a press on QUEUE's, TASKS', MEMBERS' or the left panel's thumb went to the row under it: it opened the entry and dragging selected text. The shared fix for this is in `aura/panel-scrollbars-drag-rus412`, which is in the merge queue. The conflict the queue warned about in `app/mouse.rs` is resolved and pushed.
- **Dialogs and the TO-DO drawer are still unregistered.** The QUEUE entry and the other dialogs (help, plan, model and folder pickers) draw a scrollbar through `aura-ui-widgets`' `Modal`, and nothing registers it. On top of that, `App::modal_mouse` drops any scrollbar grab on every event (`release_pointer`). The TO-DO drawer scrolls with the wheel but draws no scrollbar at all, so there is nothing to grab.
- **A held drag can be taken by other handlers.** `mouse_on_chrome` asks the queue panel, the plan bar, the TO-DO drawer and the bench panel before the scrollbar. A held drag that passes over one of them, or a release there, can be handled by it instead. The thumb also has no hover or pressed look, so nothing shows that it can be grabbed.

## Changes

- **Held drags first.** While a scrollbar is held, its Drag and Up events go to it before any other handler, the modal's included. The view follows the pointer's row anywhere, over another panel or past the window, until release. The grab offset (`anchor`) keeps the thumb under the point it was grabbed. A press on the track away from the thumb jumps it to centre on the pointer, as it does now.
- **Dialog scrollbars.**
  - `ModalArea` gains `scrollbar: Option<Rect>`, the track `Modal::draw_scrollbar` drew.
  - The modals renderer records it as `ScrollTarget::Modal(Dialog)`, with the dialog's `ListScroll` values.
  - A drag sets `help_scroll` for HELP, PLAN and the merge entry, and the picker's scroll (detached from its highlight) for MODELS and FOLDERS.
  - In `modal_mouse`, only the dialog's own bar is grabbed, and a held one is not dropped.
- **TO-DO drawer scrollbar.**
  - While the drawer's rows scroll, it draws the standard scrollbar on its right border, counted in entries: total entries, entries shown, first shown.
  - It records the bar as `ScrollTarget::TodoDrawer`, and a drag sets `history_scroll` to the entry the thumb points at. This is the wheel's unit, so paging loads as it already does.
- **Hit area.** It stays the track plus the blank columns beside it: two for the chat and dialogs, the one every list row leaves blank for panels and the drawer. In the desktop window that is two or three cells, 17 to 26 px, against a thumb drawn a few px wide. I measured the side panel's border 23 px in from the window's right edge, so the resize band does not cover it.
- **Hover and pressed look.**
  - `App` keeps which bar the pointer is over (updated on Moved and cleared with the hover) and which is held. It is part of `PointerLook`, so the desktop redraws.
  - After a bar is drawn, the renderer recolours its thumb cells with existing tokens: `muted` at rest, `text` under the pointer, `primary` while held. A dialog's thumb, already `foreground` at rest, takes `primary` while held. No new colours.
  - The native-chat path in the desktop clears the bar hover when the pointer moves into the chat text.

## Not in this change

The flow canvas, its timeline and the GRAPH tree draw a scrollbar over the chat panel, but they pan or scroll by their own models. Their scrollbars stay display-only, which is recorded in the report. The wheel's behaviour is unchanged.

## Tests

The tests are deterministic, with no sleeps.

- **Hit area:** a press on the thumb and on each blank column inside the reach grabs it; one column further in does not. Checked for a side panel, a dialog and the drawer.
- **Drag outside the bar:** grab QUEUE's thumb, drag with the pointer far left over the chat and above the screen, and the list follows the row. A drag across the TO-DO drawer and the queue panel keeps scrolling the held bar, and the release lets go.
- **Grab offset:** grab the thumb three rows below its top and move one row down; the thumb's top moves one row and the view moves in proportion.
- **Track click:** a press below the thumb jumps it there, and nothing is selected or opened.
- **Dialogs and drawer:** dragging the merge entry dialog's bar and the help's scrolls them. Dragging the TO-DO drawer's bar shows later entries.
- **Look:** the thumb's fg is `muted` at rest, `text` on hover and `primary` while held.
- **Desktop:** in the window, a QUEUE drag whose pointer leaves the panel keeps scrolling.

## Decisions

- Track clicks jump to the pointer rather than paging. That is what the chat already does, and it is the brief's "jumps".
- The hit area stays in cells rather than growing in pixels. Wider would take clicks from row text and the divider beside the chat.
