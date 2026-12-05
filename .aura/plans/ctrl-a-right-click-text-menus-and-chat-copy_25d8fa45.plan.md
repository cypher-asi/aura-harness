---
name: Ctrl+A, right-click text menus and chat copy
overview: Give every text input a selection (Ctrl+A selects all), add one shared right-click text menu (Cut, Copy, Paste, Select all, each enabled only when it applies) used by the input and the chat, and make the desktop's native chat copy a selection when the drag ends, as the rest of the app already does.
created_at: 2026-12-04T15:29:22Z
author: d360edb887fbb33511cb742fc9c046da5b4b5b62479be4b9000031770ad32f01
model: claude/claude-opus-5-5
machine: aura-rus356-d360
todos:
- id: line-select
  content: Add LineSelection and edit_selected; thread selection through edit_line and its three callers; move line_edit tests out
  status: pending
- id: input-select
  content: 'Add input_select.rs: select all, delete, copy, cut, masked check; wire request_copy, Ctrl+X, paste replace, selection clearing'
  status: pending
- id: draw-selection
  content: 'Draw the selection: terminal input spans, InputRow.selected plus desktop shade, channel form selection_line, HeadingEdit'
  status: pending
- id: menu-disabled
  content: 'Add disabled rows to MenuRow and ContextMenu: faint drawing, key skipping, no-op run'
  status: pending
- id: text-menu
  content: Add context_menu/text.rs with TextTarget, the Cut/Copy/Paste/Select all items, right_click moved from mouse.rs, prompt-state menus
  status: pending
- id: desktop-chat
  content: 'Desktop: copy on chat drag release, right-click chat menu, copy_selection order, clear input selection'
  status: pending
- id: tests
  content: Write tests for select-all, menu actions, chat copy, widgets and desktop, and update the existing tests
  status: pending
- id: docs
  content: Update docs/cli.md and help_text, and add the changelog.d entry
  status: pending
- id: checks-ship
  content: Run fmt, clippy, tests and check_file_size.sh, then git_ship and report the queue id
  status: pending
---

# Ctrl+A, right-click text menus and chat copy

Give every text input a selection (Ctrl+A selects all), add one shared right-click text menu (Cut, Copy, Paste, Select all, each enabled only when it applies) used by the input and the chat, and make the desktop's native chat copy a selection when the drag ends, as the rest of the app already does.

## Todos

- [ ] Add LineSelection and edit_selected; thread selection through edit_line and its three callers; move line_edit tests out
- [ ] Add input_select.rs: select all, delete, copy, cut, masked check; wire request_copy, Ctrl+X, paste replace, selection clearing
- [ ] Draw the selection: terminal input spans, InputRow.selected plus desktop shade, channel form selection_line, HeadingEdit
- [ ] Add disabled rows to MenuRow and ContextMenu: faint drawing, key skipping, no-op run
- [ ] Add context_menu/text.rs with TextTarget, the Cut/Copy/Paste/Select all items, right_click moved from mouse.rs, prompt-state menus
- [ ] Desktop: copy on chat drag release, right-click chat menu, copy_selection order, clear input selection
- [ ] Write tests for select-all, menu actions, chat copy, widgets and desktop, and update the existing tests
- [ ] Update docs/cli.md and help_text, and add the changelog.d entry
- [ ] Run fmt, clippy, tests and check_file_size.sh, then git_ship and report the queue id

<!-- end of generated header: edit below -->

## How it works today

The desktop app (`crates/surface/aura-desktop`) is the terminal UI (`crates/ui/aura-ui-terminal`, the `App`) drawn in a GPU window. The chat and the input box's text are painted natively by the window; everything else, menus included, is the App's grid of cells.

- **Input.** `app/line_edit.rs::edit_line` edits every line (the input box through `App::edit_input`, the channel form's fields, a channel group's in-place rename). There is no selection at all; Ctrl+A is readline's "jump to start". A right click in the input box pastes (`mouse.rs::right_click`, and `paste.rs::paste_on_prompt_right_click` while a sign-in or integration prompt waits).
- **Menus.** There is already one right-click menu component: `components::menu` in `aura-ui-widgets` draws, places and hit-tests it, and `app/context_menu/` holds its state (`ContextMenu`, `MenuTarget`, `MenuItem`), opening, keys/pointer and running. Rows have no disabled state, and menus only work while the chat is Idle or Processing.
- **Copy on select.** In the grid, releasing a drag selection copies it at once (`mouse.rs::finish_selection` sets `copy_requested`; the host copies after the frame and the notice says "Copied N characters"). That is the "auto-copy" the side panels and other views have. The desktop's native chat (`shell/pointer/chat_select.rs`) only copies on Ctrl+C / Ctrl+Shift+C: `release_chat` just ends the drag. A right click over the native chat is passed to the App, which has no menu for the chat, so nothing happens.

## Phase 1: a selection in every line editor

A new module `app/line_select.rs` holds `LineSelection { anchor, cursor, len }`: the selection runs from `anchor` to the cursor and counts only while the cursor and the text's length are what they were when it was made. That makes a stale selection impossible without touching the ~57 places that rewrite the input. It has `select_all`, `range(text, cursor) -> Option<Range<usize>>` and `edit_selected(text, cursor, selection, key) -> Option<LineEdit>`:

- Ctrl+A (or Super+A, as `is_paste_key` takes Super+V) selects the whole line.
- With a selection, a typed character replaces it; Backspace, Delete and every word/line delete key (Ctrl+W/H/U/K, Alt+D, Ctrl/Alt+Backspace/Delete) delete it; plain Left/Right collapse it to its start/end. Any other key drops it and goes on as before.

`edit_line` gains a `selection: &mut Option<LineSelection>` argument and calls `edit_selected` first; its old `Ctrl+A => start` arm goes (Home still does that). Its three callers pass their selection: `InputState` gets `selection: Option<LineSelection>`, the channel form's text field struct and `GroupRename` get one each. `line_edit.rs` is at 386 lines, so its tests move to `app/line_edit/tests.rs` (module directory) to stay under 500.

A new `app/input_select.rs` gives the input box its operations on top of that:

- `input_selection()` (byte range), `select_all_input()`, `clear_input_selection()` (pub, for the desktop), `delete_input_selection()`.
- `input_is_masked()`: moved out of `renderer/input/composing.rs::masked` so the renderer and the menu share it. Masked inputs (password, link code, secret integration key) never give their text to Cut or Copy.
- `copy_input_selection() -> bool` (pub) queues the selected text like `copy_chat_text` does; `cut_input_selection()` copies then deletes.
- `request_copy` tries the input's selection first, then the grid's. In `keys/mod.rs::handle_key`, Ctrl/Super+X cuts when the input has a selection and only otherwise toggles the full-screen chat.
- `paste.rs::insert_pasted` and `images/mod.rs::insert_text` delete the selection before inserting, so a paste replaces it.
- A left press in the input box (`mouse.rs::press_input`) and a new grid selection (`drag_scroll.rs::new_selection`) drop the input's selection, so Ctrl+C copies whatever was selected last.

### Drawing the selection

- **Terminal input.** `renderer/input/mod.rs::Shape` gets `selected: Option<Range<usize>>` in chars of the shown text (none while an input method composes). `plan` takes a `host` flag; when the App draws the text itself, a new `spans.rs::select_spans` splits the styled spans at the selection's ends and gives the selected part `theme.colors.selection` background and `theme.colors.on_selection` text, keeping chip underlines.
- **Desktop native input.** `view/chat/input.rs::InputRow` gets `selected: Option<Range<usize>>` (bytes of the row), filled in `renderer/input/native.rs` with `composing::row_bytes`, as composing is. `aura-desktop/src/chat/input.rs::paint_row` shades those bytes under the text in the accent at `SELECTION_ALPHA`, the native chat's selection colour (`chat/paint.rs`, made `pub(super)`).
- **Channel form and group rename.** `aura-ui-widgets` `modal/parts.rs` gets `selection_line(lead, text, selected, width, style, theme)` beside `caret_line`, used by `renderer/modals/channel_form.rs::value_line` when the focused field has a selection. `HeadingEdit` gets `selection: Option<Range<usize>>`, drawn by `list_heading.rs::edit_row` in the same selection colours. Neither gets a right-click menu: the modal and the rename take the pointer whole today, and the menu is asked for the input and the chat.

## Phase 2: one shared text menu

### Disabled rows in the menu component

`components::menu::MenuRow` gets `disabled: bool` and a `disabled(self, bool)` builder. `menu_lines`/`row_line` draw a disabled row in `theme.colors.faint` and never light it. `ContextMenu` gets `disabled: Vec<MenuItem>` (empty for every existing menu) and `is_disabled(item)`; `renderer/context_menu.rs` marks those rows. Up/Down/Home/End skip disabled items, a menu opens on its first enabled item, and Enter or a click on a disabled item does nothing and leaves the menu open (`context_menu/input.rs`, `run.rs`).

### The text menu

A new `app/context_menu/text.rs` is the shared component:

```rust
/// What a text menu was opened on.
pub(crate) enum TextTarget {
    /// The input box: Cut, Copy, Paste, Select all
    Input,
    /// The chat: Copy, of what was selected when it opened
    Chat(Option<ChatCopy>),
}
pub(crate) enum ChatCopy {
    /// A selection of the grid's cells, put back and copied after the next frame
    Grid(Selection),
    /// Text the front end selected in the chat it draws
    Text(String),
}
```

`MenuTarget::Text(TextTarget)` and `MenuItem::{Cut, Copy, Paste, SelectAll}` ("Cut", "Copy", "Paste", "Select all") are added. `open_text_menu(target, anchor)` builds the items and disabled list from one `offers()` table, and `run_text_item` runs them. Another place gets the menu later by adding a `TextTarget` variant.

| Item | Input offers it | Enabled when |
|---|---|---|
| Cut | yes | a selection, input not masked |
| Copy | yes, and the chat | a selection (input not masked) / something selected in the chat |
| Paste | yes | always: the clipboard is read only when it runs (`request_paste`) |
| Select all | yes | text, not already all selected |

The chat keeps the selection in the target because every key runs `clear_selection` before the menu sees it, so Enter would otherwise copy nothing.

### Where it opens

- `mouse.rs::right_click` moves into `text.rs` (mouse.rs is at exactly 500 lines, so this also makes room for the `press_input` line). A right click in the input box opens the input's menu instead of pasting. On the chat pane, when nothing else took it (a link is still copied by `copy_link_at`), it opens the chat menu with the grid selection, which it does not clear.
- While a prompt waits (sign-in email, password, code, integration key, workflow name, attach path), `mouse_taken_first` routes the pointer to the open menu or opens the input's menu on a right click in the box, instead of `paste_on_prompt_right_click`, which goes. A new `App::context_menu_allowed()` (any menu while Idle/Processing, the input's while a prompt answer is typed) replaces the state checks in `render_context_menu` and `handle_context_menu_key`.
- New pub `App::open_chat_text_menu(cell, selected: Option<String>)` for the desktop.

## Phase 3: chat copy in the desktop

- **Copy on release.** `shell/pointer/chat.rs::release_chat` copies the selection after ending the drag (`copy_chat_selection`, which already does nothing for an empty one). A drag or a double/triple click now copies as the grid does, with the same "Copied N characters" notice.
- **Right click.** `button_down` hands every button to `press_chat(at, button, now)` (replacing the left-only block, so `button_down` stays under 50 lines). A right press over the chat calls `open_chat_text_menu` with the cell and `selection.text(doc)` and is not passed on. The menu is drawn in the grid over the chat, which existing menus already do.
- **Keys.** A new `Shell::copy_selection()` in `chat_select.rs` tries `tui.copy_input_selection()` and then `copy_chat_selection()`. `keys.rs` (497 lines) swaps its two `copy_chat_selection()` calls for it, net zero lines. `select_chat_from` calls `tui.clear_input_selection()`. Ctrl+A needs nothing in the desktop: the window passes it to the App unchanged, and Super+A arrives as Super.

## Tests

- **`line_select` unit tests** (table-driven): Ctrl+A and Super+A select all; typing replaces; each delete key deletes the selection; Left/Right collapse; a stale selection (cursor or length changed) counts as none; an empty line selects nothing.
- **`app/tests/input_selection.rs`**: Ctrl+A then Ctrl+C gives the whole input from `take_copy_text`; Ctrl+X cuts it and leaves the box empty, and without a selection still toggles the full-screen chat; a paste replaces the selection; a password prompt refuses to copy; the selection is drawn in the selection colours in the terminal renderer and handed over as `InputRow::selected` when hosted.
- **`context_menu/tests/text_menu.rs`**: right click in the input lists Cut, Copy, Paste and Select all, with Cut/Copy/Select all disabled on an empty input and Paste enabled. Picking Select all selects; picking Copy/Cut copies; picking Paste asks for the clipboard; Enter on a disabled item keeps the menu open and changes nothing; the keys skip disabled rows. A right click in a sign-in prompt opens the same menu. In the chat pane, a right click after a drag selection lists Copy, and picking it copies the selection, by click and by Enter. `right_click_in_the_input_box_asks_for_a_paste` becomes "opens the text menu". Prompt-paste tests in `tests/integrations.rs` follow.
- **Widget tests** (`components/menu/tests.rs`, `list_heading/tests.rs`, `modal/parts.rs`): a disabled row is drawn in `faint` and never lit; `selection_line` and an edited heading shade the selected text. Existing `HeadingEdit { .. }` literals add `..Default::default()`.
- **Desktop** (`shell/pointer/tests/chat_select.rs`): a drag over a reply yields `Effect::Copy` on release with no key. The existing `drag` helper drains that copy so the Ctrl+C tests still see exactly one. A right click on selected chat text draws a menu with "Copy", and picking it yields `Effect::Copy`. Ctrl+C after Ctrl+A in the input copies the input, not an older chat selection. `native_input.rs`: a selected input paints a shade under its text.

## Docs, checks and shipping

- **Docs.** `docs/cli.md`, "Input in the terminal": a bullet on Ctrl+A, the right-click menu and copy-on-select in the chat; the "Prompts" bullet now says a right click opens the menu. `help_text.rs` gets a Ctrl+A row and Ctrl+X reads "Cut the selection, else chat full screen".
- **Changelog.** `repos/aura-harness/changelog.d/ctrl-a-right-click-menus-and-chat-copy-rus356.md`.
- **Branch.** Work stays on the task's branch, `aura/ctrl-a-right-click-menus-and-chat-copy-rus356`.
- **Checks**, from `repos/aura-harness`:
  - `cargo fmt --all`
  - `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
  - `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`
  - `bash scripts/check_file_size.sh`
- **Ship** with `git_ship`. If the queue warns of conflicts with the agent-link-hover, collapsible-animation or queue-panel work, pull main, resolve and ship again. Report the queue entry id(s).

## Decisions

- **Ctrl+A** selects all in every line editor, in the terminal too; readline's "start of line" stays on Home. Super+A does the same for macOS.
- **The selection** is only ever made by Ctrl+A or the menu's Select all. No Shift+arrow or mouse-drag selection in the input; the model allows adding them later.
- **Paste** is always enabled in the input menu, because the clipboard is only read when it runs. An empty clipboard says so in the existing notice.
- **Masked inputs** (password, code, secret key) disable Cut and Copy.
- **The chat menu** offers Copy only, enabled while text is selected. A right click does not select the word under it.
- **The channel form and group rename** get Ctrl+A and its highlight but no right-click menu.
