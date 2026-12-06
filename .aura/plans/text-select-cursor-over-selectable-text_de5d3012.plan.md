---
name: Text-select cursor over selectable text
overview: Show the I-beam (winit CursorIcon::Text) over every piece of selectable text in the desktop window, and keep it for the whole of a selecting drag even off the text. The cursor goes back to what is under the pointer on release. Links and buttons keep the hand.
created_at: 2026-12-06T02:21:09Z
author: b65386e1b227e7758e038be0692c9e5bf15d264e8f8231dc94fd7cdf6d228c3b
model: claude/claude-opus-5-5
machine: aura-rus544-b653
todos:
- id: tui-query
  content: Add app/selection/text_cursor.rs with selecting_text and over_selectable_text plus module doc
  status: pending
- id: tui-tests
  content: Add aura-ui-terminal app/tests/text_cursor.rs for panel text, links/rows, drag past edge, agents panel
  status: pending
- id: desktop-cursor
  content: 'Restructure cursor.rs: drag_cursor, resize_cursor, hover_cursor, over_text; add chat_dragging; doc the I-beam choice'
  status: pending
- id: desktop-release
  content: Re-hover after a chat drag release and refresh chat hover after input release in pointer/mod.rs
  status: pending
- id: desktop-tests
  content: 'Add pointer/tests/text_cursor.rs: hover text/link, drag off text, release, input text'
  status: pending
- id: checks-ship
  content: Changelog entry, cargo fmt, clippy -D warnings, tests of both crates, file-size check, git_ship
  status: pending
---

# Text-select cursor over selectable text

Show the I-beam (winit CursorIcon::Text) over every piece of selectable text in the desktop window, and keep it for the whole of a selecting drag even off the text. The cursor goes back to what is under the pointer on release. Links and buttons keep the hand.

## Todos

- [ ] Add app/selection/text_cursor.rs with selecting_text and over_selectable_text plus module doc
- [ ] Add aura-ui-terminal app/tests/text_cursor.rs for panel text, links/rows, drag past edge, agents panel
- [ ] Restructure cursor.rs: drag_cursor, resize_cursor, hover_cursor, over_text; add chat_dragging; doc the I-beam choice
- [ ] Re-hover after a chat drag release and refresh chat hover after input release in pointer/mod.rs
- [ ] Add pointer/tests/text_cursor.rs: hover text/link, drag off text, release, input text
- [ ] Changelog entry, cargo fmt, clippy -D warnings, tests of both crates, file-size check, git_ship

<!-- end of generated header: edit below -->

## How it works today

The desktop window picks its cursor in `Shell::cursor_icon` (`crates/surface/aura-desktop/src/shell/pointer/cursor.rs`), which the event loop applies in `window/mod.rs`. Only the chat the window draws itself shows the I-beam, through `chat_cursor` in `pointer/chat.rs`: `ChatHit::Text` gives `CursorIcon::Text`, and every other hit (link, copy button, fold, attachment) gives `CursorIcon::Pointer`, the hand. Everything else falls back to `Default`:

- Text the terminal UI lets you select in a panel (side panel tabs, Record panel, detail views, the log or terminal in the chat panel) shows the arrow. These selections use the shared cell selection in `aura-ui-terminal` (`app/selection.rs`, `app/drag_scroll.rs`, `App::press_panel`).
- The input's text, which the window draws (`pointer/input_select.rs`), and the one-line fields such as the agents search (`app/line_field`) also show the arrow. No text input shows an I-beam yet, so I will add it over input and field text as well. This covers the "text inputs keep their I-beam" case without any special handling.
- During a chat drag, the I-beam only holds by accident: `chat_hover` is not updated while the button is down. On release it stays stale until the pointer moves again.

zui has a `Cursor` enum (`Text` = I-beam, `Pointer` = hand, used by its `text_input` and `button`), but the app's selectable text does not go through zui hit nodes. So there is no shared zui component to change. The shared behaviour lives in the terminal UI's `App` (one selection model for every panel, every field and the input) and in the desktop shell's chat and input. The cursor rule goes in those two places, not at individual call sites.

**Decision: the I-beam, not the hand.** winit's `CursorIcon::Pointer` is the hand, and the code already uses it for "a click does something" (links, tabs, buttons, tokens). zui uses the same split. "Highlighting text should show cursor pointer" is read as the text-select cursor. Switching to the hand would be a one-line change in `cursor.rs` (`text_cursor`), and the report will say so.

## Terminal UI: where text can be selected

Add a module `crates/ui/aura-ui-terminal/src/app/selection/text_cursor.rs`, declared with `mod text_cursor;` in `app/selection.rs`. It cannot go in `app/mod.rs`, which is already at the 500-line limit. Its module doc records the I-beam choice and notes that the terminal cannot set the pointer's shape, so only front ends with their own pointer read these methods. It adds two public, `#[must_use]` methods on `App`:

- `selecting_text(&self) -> bool`: true while a drag is selecting. That means a panel or docked selection is held (`select.selecting`) and has left the cell it started on (`!Selection::is_empty`), or a field's text is being dragged (`field_dragging`), or the input's text is (`input_dragging`). A press on a link or row that has not moved therefore keeps its own cursor, and once it drags into a selection it becomes text.
- `over_selectable_text(&self, column, row) -> bool`: true where a press would start selecting text and nothing clickable is there. It returns false while a modal or a prompt holds the pointer (state not Idle or Processing), on an open context menu, on the notice, or on a scrollbar. It returns true on a field's text (`field_at`) or on the input's text as the terminal drew it (`input.cells` gives a `Char` inside `areas.input`). It returns false where `hover_target` finds something clickable, so links, rows, tabs and buttons keep the hand or arrow. Otherwise it is true in a panel's scroll view (`scroll_view_at`) or its `selectable_area`. The agents panel has no selectable area. The chat panel is excluded while it shows the graph, the flow view or the swarm view, where a drag pans.

Split it into small private helpers so no function goes over 50 lines.

## Desktop: one cursor rule

In `pointer/cursor.rs`, rewrite `cursor_icon` as a chain of small steps, each under 50 lines, and extend its module doc with the rule and the I-beam decision:

```rust
self.lightbox_cursor()
    .or_else(|| self.overview_cursor())
    .or_else(|| self.drag_cursor())      // Grabbing, then Text while selecting_text()
    .or_else(|| self.resize_cursor())    // window edge, divider
    .or_else(|| self.chat_cursor())      // unchanged: Text on text, hand otherwise
    .unwrap_or_else(|| self.hover_cursor()) // hand, else Text over text, else Default
```

- `selecting_text` on `Shell` is true when the window's chat is dragging a selection, or when the input's text is pressed (`input_pressed`), or when `tui.selecting_text()` is true. It wins over every hover, so the I-beam holds over links, the tab bar or another panel for the whole drag. Add `pub(super) fn chat_dragging(&self) -> bool` to `pointer/chat_select.rs`, reading `ChatSelect::dragging`.
- `over_text` reads the pointer's `on_grid`. It is false on a popup (`on_overlay`), on a canvas (`canvas_point`), or over the window's chat (`over_chat`), where `chat_cursor` already decided and the blank space between messages keeps the arrow as today. It is true on the input's text (`painter.chat().input().char_at`); the token hand is checked before this. Otherwise it is `tui.over_selectable_text(cell)`.

## Back to normal on release

In `pointer/mod.rs` `button_up`, after `release_chat()` returns true, call a new `rehover()`. It works out the hover again where the pointer was let go, as a move there would: `pointer_moved(self.chat_point(on_grid))`, or it clears `chat_hover` when the pointer is off the grid. This lights and sets the cursor for what is under the pointer (a link's hand, a tab, a resize edge) without waiting for the next motion.

Make `release_input_selection` return whether a press was released. When it was and the pointer is over the window's chat, call `point_chat(at)` so chat text under it shows the I-beam. Grid drags already re-hover in the terminal UI's `release_left`.

## Tests

Desktop: add `pointer/tests/text_cursor.rs`, registered in `pointer/tests/mod.rs`, using the `native()` stage and `spot` from `native_chat.rs`:

- Hovering a reply's text gives `Text`, and the link inside that same paragraph gives `Pointer`.
- A drag from text stays `Text` over the link, over the tab bar (y above the bar) and over the side panel.
- Letting go over the link gives `Pointer` with no further move, and letting go over blank grid gives `Default`.
- The input's typed text gives `Text`, and pressing and dragging off it keeps `Text`.

Terminal UI: add `app/tests/text_cursor.rs`, registered in `app/tests/mod.rs`, reusing `right_panels`, `screen` and `pointer` from `right_panels.rs`:

- In every right panel, a text cell with no hover target is `over_selectable_text` and a link or row cell is not.
- A drag from text past the panel's bottom keeps `selecting_text()` true, and the release ends it.
- The agents panel is never selectable text.

## Finishing

Call `git_start_task` and add `repos/aura-harness/changelog.d/<branch tail>.md`. From `repos/aura-harness`, run:

- `cargo fmt`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then `git_ship`. The terminal UI's own drawing is untouched. This work does not touch the running tool rows, the composer's mentions or the channel chat padding.

## What could go wrong

- Re-hovering on release could change what a test expects to stay lit after a click. Clicks run through the same hit table the painter drew, so the hit should be unchanged, but the full `aura-desktop` suite will confirm.
- Calling `hover_target` once per event-loop wake is the same work as one pointer move, which is cheap enough.
- Modals (such as the merge entry modal, which has its own selectable body) are left out for now and keep the arrow. The report will name this.
