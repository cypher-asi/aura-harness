---
name: 'Notes desktop gaps: IME, native sidekick, polish'
overview: Make the desktop Notes editor take input-method text, draw the Ctrl+K sidekick with the desktop's native chat input, and add the plan's u5 polish (selection toolbar, drag to move, streaming edit preview, send note to channel), each with tests, landing in three queue entries.
created_at: 2026-12-09T11:09:14Z
author: 0db592f567846082274e932f5baaf39f5c17ba8af76dfb88559b10aaa6c36a2c
model: claude/claude-opus-5-5
machine: aura-rus781-0db5
todos:
- id: ime
  content: 'Phase 1: IME in Notes editor, search and fields (terminal splice + desktop wants_ime/ime_area) with tests'
  status: pending
  phase: Phase 1
- id: ship1
  content: Ship phase 1 through the merge queue
  status: pending
  phase: Phase 1
- id: sidekick
  content: 'Phase 2: sidekick column uses the App''s real input box (native on desktop), keys and attach, tests and snapshot'
  status: pending
  phase: Phase 2
- id: toolbar
  content: 'Phase 3: selection toolbar with tests'
  status: pending
  phase: Phase 3
- id: drag
  content: 'Phase 3: drag to move notes and folders with tests'
  status: pending
  phase: Phase 3
- id: ghost
  content: 'Phase 3: streaming edit preview (edit_preview in core, ghost in editor) with tests'
  status: pending
  phase: Phase 3
- id: send
  content: 'Phase 3: send note to channel with tests'
  status: pending
  phase: Phase 3
- id: docs
  content: docs/notes.md decisions, help text, changelog entries; fmt, clippy, tests; ship
  status: pending
  phase: Phase 3
---

# Notes desktop gaps: IME, native sidekick, polish

Make the desktop Notes editor take input-method text, draw the Ctrl+K sidekick with the desktop's native chat input, and add the plan's u5 polish (selection toolbar, drag to move, streaming edit preview, send note to channel), each with tests, landing in three queue entries.

## Todos

- [ ] Phase 1: IME in Notes editor, search and fields (terminal splice + desktop wants_ime/ime_area) with tests
- [ ] Ship phase 1 through the merge queue
- [ ] Phase 2: sidekick column uses the App's real input box (native on desktop), keys and attach, tests and snapshot
- [ ] Phase 3: selection toolbar with tests
- [ ] Phase 3: drag to move notes and folders with tests
- [ ] Phase 3: streaming edit preview (edit_preview in core, ghost in editor) with tests
- [ ] Phase 3: send note to channel with tests
- [ ] docs/notes.md decisions, help text, changelog entries; fmt, clippy, tests; ship

<!-- end of generated header: edit below -->

## What is there now

The desktop runs the terminal UI's `App` and paints its cells; the chat panel's conversation and input are drawn natively when `App::set_host_chat` is on. In Notes, an exploratory desktop test showed:

- The sidekick's conversation is already handed over (`chat_view().body` sits in the sidekick column), but its input is a stand-in: Notes' own `› ▏` line in cells (`side.line`), with no caret, no editing and no input method.
- `Shell::wants_ime` is true only while `hosted_input()` exists, so the window never allows an input method in Notes: the editor, the search row and name fields get no composition at all.

## Phase 1: IME in the Notes editor

- `aura-ui-terminal`: `App::text_caret()` names the cell of the caret of a cell-drawn text field that has the keys (the note's editor, Notes' search row and name fields). The composition the window sets with `set_input_composing` is kept whether or not the chat is hosted, and Notes draws it at that caret: spliced into the editor's row (underlined, the block caret at the composition's own caret) and into the search/field text. Nothing is typed until the commit.
- `aura-desktop`: `wants_ime` is also true while `text_caret()` is some; `ime_area` falls back to that cell in window pixels, so the candidate window sits under the caret. Commits already type through `handle_key`, which reaches the editor.
- Tests: terminal unit tests for the splice (CJK width, caret inside the composition, read-only); desktop tests: composition shows and isn't typed, a commit types once into the note (`Edited` sent), dead keys (`´` composing then `é` committed), Escape's unanswered cancel, and that leaving the editor ends composing.

## Phase 2: the sidekick in the native chat view

- Notes' stand-in line goes. The sidekick column draws the conversation with `render_chat_panel` (as now) and the App's real input box under it with `input::show_input`, so the desktop hosts both: native text, caret, selection, IME and attachment chips.
- Keys while the sidekick has them go to the chat input (`handle_chat_key`); Notes keeps Esc/Tab (back to the note), Ctrl+E (edit switch), Ctrl+T (attach) and plain Enter, which sends the input's text with the note's `<file>` block when attached. The draft is the sidekick agent's own (the App's per-agent drafts).
- Tests: terminal (keys, attach, send), desktop (input hosted inside the column, typing and IME composing land in the sidekick's input, Enter sends `UserMessage` to the chat's agent, conversation body inside the column), and a pixel snapshot of the column.

## Phase 3: u5 polish

- **Selection toolbar:** with a non-empty selection in the editor, a one-row toolbar (`B I U <> ⧉ Ask`) floats over the selection's first row (below when at the top); clicks run Ctrl+B/I/U/E, copy, or open the sidekick with the selection quoted. Drawn as cells, so the terminal and desktop share it.
- **Drag to move:** pressing a note or folder row in the list and releasing over a folder or root row sends `NotesRequest::Move`; the target row is highlighted while dragging; dropping on itself or its own subtree does nothing.
- **Streaming edit preview:** while the note's sidekick chat is on screen and an `edit_note` tool call streams (`ShowTool`/`UpdateToolArgs`), a ghost layer shows what it will do: the text it replaces struck through and the new text inserted as ghost text, outside undo and autosave. A pure lenient reader of the partial JSON lives in `aura-core-notes::edit_preview`. The ghost goes when the tool completes or fails.
- **Send note to channel:** `Ctrl+Shift+S` in Notes (and the list's `s`) opens a picker of channels; picking one posts the note as an attachment block to that channel's chat (`UiEvent::UserMessage` to its coordinator).
- Help text and `docs/notes.md` gain the keys.
- Tests for each: unit tests in core and terminal, goldens for the toolbar and ghost, desktop tests for drag and the toolbar click.

## Boundaries

No changes to `aura-store-notes::sync`, the cloud client or `SyncCloud` (RUS779's work). Choices the plan left open are recorded in `docs/notes.md`'s Decisions.

## What needs a real display

Real input methods (ibus/fcitx5 Mozc and Pinyin, macOS, Windows TSF), dead keys on a real layout, the candidate window's placement, and the look of the native sidekick column at real DPI can only be checked by hand; the tests drive the shell's `ime_preedit`/`ime_commit` the way winit does.
