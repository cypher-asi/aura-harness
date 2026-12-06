---
name: Text input selection and context menu
overview: 'Give the shared line editor desktop text-field selection: Shift+keys, click/drag/double/triple click, drag-past-edge autoscroll, and a text menu whose Paste follows the clipboard. The logic lives in the terminal App so the desktop''s native input, the terminal''s input, and every field built on `line_edit` get it.'
created_at: 2026-12-05T20:13:01Z
author: f8b56d67e85f870766779228caffe31073ba486356804476b3425bd3dd7e510a
model: claude/claude-opus-5-5
machine: aura-rus472-f8b5
todos:
- id: units
  content: Split line_select.rs into line_select/ with SelectUnit, unit_at, extend, ClickCounter, LineSelection::new/anchor, and tests
  status: pending
- id: shift-keys
  content: Shift+Left/Right/Home/End (word variants) in edit_line_around; Shift+Up/Down in keys/chat.rs
  status: pending
- id: app-pointer
  content: 'App input_pointer: press_input_char, drag_input_to, tick stepping past edges, release, view pin; hosted press keeps selection'
  status: pending
- id: terminal-cells
  content: Record areas.input_text in renderer/input/cells.rs and route terminal mouse Down/Drag/Up to the input pointer API
  status: pending
- id: peek
  content: clipboard::peek() in aura-ui-widgets, ClipboardPeek on App, Paste disabled on Empty in the text menu
  status: pending
- id: desktop
  content: 'Desktop: input_select.rs press/drag/release with ClickCounter and Shift, InputPainted::drag_point, tick autoscroll, move edge() out of pointer/mod.rs'
  status: pending
- id: tests
  content: App, text menu and desktop tests for clicks, words, drag extension, replace-on-type, autoscroll and menu states
  status: pending
- id: docs-ship
  content: Update docs/cli.md, add changelog.d entry, run fmt, clippy, check_file_size.sh and crate tests, then git_ship with design notes
  status: pending
---

# Text input selection and context menu

Give the shared line editor desktop text-field selection: Shift+keys, click/drag/double/triple click, drag-past-edge autoscroll, and a text menu whose Paste follows the clipboard. The logic lives in the terminal App so the desktop's native input, the terminal's input, and every field built on `line_edit` get it.

## Todos

- [ ] Split line_select.rs into line_select/ with SelectUnit, unit_at, extend, ClickCounter, LineSelection::new/anchor, and tests
- [ ] Shift+Left/Right/Home/End (word variants) in edit_line_around; Shift+Up/Down in keys/chat.rs
- [ ] App input_pointer: press_input_char, drag_input_to, tick stepping past edges, release, view pin; hosted press keeps selection
- [ ] Record areas.input_text in renderer/input/cells.rs and route terminal mouse Down/Drag/Up to the input pointer API
- [ ] clipboard::peek() in aura-ui-widgets, ClipboardPeek on App, Paste disabled on Empty in the text menu
- [ ] Desktop: input_select.rs press/drag/release with ClickCounter and Shift, InputPainted::drag_point, tick autoscroll, move edge() out of pointer/mod.rs
- [ ] App, text menu and desktop tests for clicks, words, drag extension, replace-on-type, autoscroll and menu states
- [ ] Update docs/cli.md, add changelog.d entry, run fmt, clippy, check_file_size.sh and crate tests, then git_ship with design notes

<!-- end of generated header: edit below -->

## What exists today

Every editable line in the app goes through one editor in `crates/ui/aura-ui-terminal/src/app/`. `line_edit/mod.rs` (`edit_line`, `edit_line_around`) handles the keys. `line_select.rs` holds `LineSelection` (an anchor and a cursor, valid only while the cursor and the text length stay the same), and `input_select.rs` has the chat input's select all, copy, cut and delete. The chat input, the list search boxes (`list_search/input.rs`), channel rename and the channel form all use it, and they already draw a selection in the theme's selection colours. On the desktop, `surface/aura-desktop/src/chat/input.rs` paints `InputRow::selected` with the accent.

These already work: Ctrl/Cmd+A, Ctrl/Cmd+X/C/V, typing or pasting over a selection, and Backspace/Delete removing it. The text menu (`context_menu/text.rs`) offers Cut, Copy, Paste and Select all, but Paste is always enabled.

These are missing:
- Shift+Left/Right/Home/End (and Ctrl/Alt+Shift by word) don't extend a selection, and Shift+Up/Down don't either.
- On the desktop, a press only places the caret (`shell/pointer/chat.rs::press_input_text` calls `set_input_cursor`). There is no drag, Shift+click, double or triple click. The App's `press_input` in `mouse.rs` also wipes `input.selection` on every Down, so a selection the desktop made would be lost.
- The terminal front end doesn't map a click in the input to a character at all.
- Dragging past the box's edge doesn't scroll. Also, `renderer/input/rows.rs::shown_rows` pins the cursor's row to the bottom once the text overflows, so moving the cursor up inside the view makes the box jump.
- Paste isn't disabled when the clipboard is empty.

## Design

All selection rules live in the terminal crate. Both front ends only report points and click counts, so the desktop and the terminal behave the same and the rules can be tested without a window.

**Pure logic, `app/line_select/` (split from `line_select.rs` into `mod.rs`, `units.rs`, `clicks.rs`, `tests.rs`):**
- `LineSelection::new(anchor, cursor, text)` and `anchor()`, keeping the existing staleness invariant.
- `SelectUnit { Char, Word, Line }` with `of_clicks(n)`: 1 is Char, 2 is Word, 3 is Line, and a fourth click starts over.
- `unit_at(text, byte, unit)`. A word is a run of word characters (alphanumerics and `_`, the same class `line_edit` uses), or a run of blanks, or a run of other symbols. A line is the logical line between `\n`s without the newline, so a single-line field gets the whole field.
- `extend(text, anchor: Range, to, unit) -> (anchor_end, cursor)`. This is a drag after a press of that unit: the selection always contains the first unit, and grows by whole units toward the pointer, with the cursor at the end that moves. Every range is passed through `atoms::cover`, so a chip is selected whole.
- `ClickCounter::press(now: Instant, at: (f32, f32), slop) -> u8`: within 400 ms and the slop it counts 2, then 3, then wraps to 1. The time is passed in, so the tests use fixed instants. It is exported from the crate root for the desktop.

**Shift keys in the shared editor (`edit_line_around`).** A Shift chord on Left/Right/Home/End, including the Ctrl/Alt word moves, runs the plain move with the selection held aside. It then sets `LineSelection::new(anchor, new_cursor)`, where the anchor is the old selection's anchor or else the old cursor. This gives every field built on the editor keyboard selection. Shift+Left/Right on an empty chat input still switch chat tabs, because `center_view_key` runs first and there is nothing to select. In `keys/chat.rs`, Shift+Up/Down extend the selection by a wrapped row, or to the start or end on the first or last row. The build should first check that no existing Shift+Up/Down binding in `keys/normal.rs` takes precedence.

**Pointer API on the App (new `app/input_pointer/mod.rs`; `InputState` gains `drag: Option<InputDrag>` and `clicks: ClickCounter`):**
- `press_input_char(chars, clicks, extend)`. Shift with a single click extends from the current anchor. Otherwise it selects the unit under the press and starts a drag. It clears the grid's selection, as other selections already do.
- `drag_input_to(InputDragPoint)` takes `Char(n)`, `Above` or `Below`. `Char` extends at once. `Above`/`Below` record that the drag is past an edge.
- `App::tick` steps a drag past an edge one wrapped row per tick, using `input_wrap::row_move`, until the button comes up. `selection_scrolling()` reports true meanwhile, so the desktop's `busy()` keeps ticking.
- `release_input_drag()` and `input_dragging()`.
- A helper `keep_input_view_on_cursor()` pins `input.input_view`. It keeps the box's current top and scrolls only as far as needed to keep the cursor's row in view, so dragging inside the box never moves the text under the pointer and dragging past an edge scrolls one row at a time. Key navigation keeps today's follow rule; only the pointer paths use the helper.
- `press_input` in `mouse.rs` leaves the input's selection and caret alone while the front end draws the input (`host.chat.input` is set). That way the desktop's press isn't undone by the Down it still forwards.

**Terminal front end.** `renderer/input/` records the shown text rows in a new `areas.input_text` (from a new `renderer/input/cells.rs`, since `mod.rs` is at 478 lines): the text's first column and row, and the char start of each shown row. `app/input_pointer/cells.rs` maps a cell to `InputDragPoint` by walking display widths, counting one column per character when the input is masked. `mouse.rs` routes Left Down on the text (with clicks counted by `ClickCounter` at `Instant::now()` and Shift from the event), Drag while `input_dragging()`, and Up to these methods. `prompt_mouse` does the same, so the sign-in and integration prompts typed in the box also select with the pointer.

**Desktop.** A new `shell/pointer/input_select.rs`:
- `press_input(at, now)` replaces `press_input_text`. It counts clicks with `ClickCounter` (slop 4 px times the display scale) and reads Shift from `self.modifiers`.
- `pointer.input_press` sends drags to `drag_input_to` and ends them on release.
- `InputPainted` (`chat/input.rs`) gains `drag_point(at)`. Above the first painted row it returns `Above` and below the last it returns `Below`. Otherwise it takes the row under the pointer's y and clamps x to the row's ends, so dragging off the sides selects to the row's start or end.

`shell/pointer/mod.rs` is at 493 lines, so `edge()` and `mouse_button()` move to `shell/pointer/edge.rs` to make room. Right-click already reaches the App's `right_click`, which opens the input's text menu. That menu is the app's one context menu, drawn by the desktop's popup code, so it follows the design system with no change.

**Paste follows the clipboard.**
- `aura_ui_widgets::clipboard` gains `peek() -> Peek { Filled, Empty, Unknown }`, which checks without reading the content. On Wayland it runs `wl-paste --list-types`; on X11, `xclip -t TARGETS`. On macOS it runs `pbpaste`, then `osascript` `clipboard info` for images. On Windows it returns `Unknown`, because PowerShell takes too long to call on every right-click.
- The App stores the peek as a `ClipboardPeek(fn() -> Peek)` newtype, which defaults to `Unknown` under `cfg(test)`. A `#[doc(hidden)] set_clipboard_peek` lets tests in both crates pin it.
- The input's text menu calls the peek once when it opens and disables Paste only on `Empty`; `Unknown` leaves Paste enabled.
- If `clipboard.rs` would pass 500 lines, it becomes `clipboard/mod.rs` plus `clipboard/peek.rs`.

## Decisions (recorded in the PR description)

- Triple-click selects the logical line, the text between line breaks. In a single-line field that is the whole field.
- A drag after a double or triple click grows by whole words or lines and never drops the first unit.
- Mouse selection covers the chat input and the prompts typed in it, in both front ends. The search boxes, channel rename and the channel form get the keyboard part through the shared editor. Their mouse handling stays as it is (a press focuses with the caret at the end); this is noted as a follow-up.
- The menu keeps the app's sentence-case label "Select all".
- Paste is disabled only when the clipboard is known to be empty; when the state can't be read (for example on Windows) it stays enabled.
- A right-click keeps the current selection.
- The view pin applies only to the pointer, so the existing tests of key scrolling still hold.

## Tests

- **`line_select/tests.rs` (table-driven):** word boundaries over `hello, wörld  foo_bar` and a chip; `unit_at` Line in multi-line and single-line text; `of_clicks` wrapping; `extend` forward and backward for Char, Word and Line; Shift+Left/Right/Home/End and Ctrl+Shift+Left keeping the anchor; a plain Left/Right collapsing the selection; typing over a Shift selection.
- **`ClickCounter`:** fixed instants inside and past 400 ms, beyond the slop, and the count wrapping.
- **`app/tests/input_pointer.rs`:** a double click selects a word and a triple click the line; Shift+click extends; dragging after a double click extends by words; `Above`/`Below` plus ticks scroll the box one row at a time with the cursor in view; release stops the drag; typing replaces a dragged selection; Backspace removes it; a press while hosted keeps the selection; terminal `handle_mouse` double-click and drag on drawn input cells.
- **`context_menu/tests/text_menu.rs`:** Cut and Copy disabled with no selection and enabled after a drag; Select all disabled when everything is selected; Paste disabled on `Empty` and enabled on `Filled` and `Unknown`.
- **Desktop `shell/pointer/tests/native_input_select.rs`:** a drag across the painted text selects that range; double and triple click; Shift+click; a held drag below an overflowing draft scrolls on ticks; a right-click opens the menu with the four items.
- Update `docs/cli.md` (the "Selecting and the text menu" bullet) and add `repos/aura-harness/changelog.d/text-input-selection-and-context-menu-rus472.md`.

## Checks before shipping

From `repos/aura-harness`, run:
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`
- `cargo test -p aura-ui-terminal -p aura-ui-widgets -p aura-desktop`

Then ship with `git_ship`. Nothing in the swarm or graph code (`app/swarm`, `app/graph`, `canvas`) is touched.
