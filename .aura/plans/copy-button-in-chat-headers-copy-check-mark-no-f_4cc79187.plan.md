---
name: 'Copy button in chat headers: copy, check mark, no fold'
overview: In the desktop app's native chat, a click on the copy button in a collapsible rows header (a boot console's) now copies the log and shows a Carbon check mark for COPIED_FLASH instead of folding the header. Every copy button's copied state also switches from the plain ✓ glyph to a new Carbon `checkmark` icon.
created_at: 2026-12-04T17:48:06Z
author: d2b4599fa853e113fb638c9ef3ba63801f42e2fe5bd87c988ca6108e60b6c577
model: claude/claude-opus-5-5
machine: aura-rus366-d2b4
todos:
- id: icon
  content: Add Icon::Checkmark (Carbon checkmark, U+10F023) with carbon.rs data, gen script entry, NOTICE and test
  status: pending
- id: copy-button
  content: CopyButton copied state uses Icon::Checkmark; fix tests expecting hosted ✓
  status: pending
- id: doc-copies
  content: Add RowCopy, ChatBlock::copies, ChatAction::CopyRow, HostedChat::copied_row; fill copies for Rows blocks
  status: pending
- id: app-copy
  content: 'App: CopyKey::NativeRow, copy_chat_row, copied_native_row, shared copy_text_of, public doc(hidden) age_copied, grid hover fix'
  status: pending
- id: desktop-spots
  content: 'Desktop: SpotKind/ChatHit::RowCopy, button-before-toggle in hit_in, row copy spots in mono rows'
  status: pending
- id: desktop-paint
  content: 'Desktop: Carbon check for code copy; paint copied row button over its cells'
  status: pending
- id: tests
  content: 'Tests: App copy_tests, desktop native_copy, hit priority'
  status: pending
- id: docs
  content: Update design-system.md and desktop-native-chat.md; add changelog fragment
  status: pending
- id: verify-ship
  content: Run fmt, clippy -D warnings, crate tests, file-size script; git_ship
  status: pending
---

# Copy button in chat headers: copy, check mark, no fold

In the desktop app's native chat, a click on the copy button in a collapsible rows header (a boot console's) now copies the log and shows a Carbon check mark for COPIED_FLASH instead of folding the header. Every copy button's copied state also switches from the plain ✓ glyph to a new Carbon `checkmark` icon.

## Todos

- [ ] Add Icon::Checkmark (Carbon checkmark, U+10F023) with carbon.rs data, gen script entry, NOTICE and test
- [ ] CopyButton copied state uses Icon::Checkmark; fix tests expecting hosted ✓
- [ ] Add RowCopy, ChatBlock::copies, ChatAction::CopyRow, HostedChat::copied_row; fill copies for Rows blocks
- [ ] App: CopyKey::NativeRow, copy_chat_row, copied_native_row, shared copy_text_of, public doc(hidden) age_copied, grid hover fix
- [ ] Desktop: SpotKind/ChatHit::RowCopy, button-before-toggle in hit_in, row copy spots in mono rows
- [ ] Desktop: Carbon check for code copy; paint copied row button over its cells
- [ ] Tests: App copy_tests, desktop native_copy, hit priority
- [ ] Update design-system.md and desktop-native-chat.md; add changelog fragment
- [ ] Run fmt, clippy -D warnings, crate tests, file-size script; git_ship

<!-- end of generated header: edit below -->

## What is broken today

The desktop draws the chat conversation itself (`aura-desktop/src/chat/`). Blocks of rows the terminal laid out (steps, shell runs, diffs, boot consoles) become one `Element::Mono`, and `Cursor::mono_rows` in `chat/block.rs` makes the **whole first row** of such a block a `SpotKind::Toggle`. A finished boot console's header is that row, and it ends in the grid's `CODE_COPY` button (`renderer/boot/mod.rs`, `header_line`). The native chat knows nothing about that button: there is no spot for it, so a click on it lands on the Toggle and folds or unfolds the console, and nothing is copied. Nothing paints a copied state for it either, because its cells come from the cached rows at rest.

The grid side is fine: `press_panel` in `app/mouse.rs` takes `copy_code_at` before the toggle, and INFO's headings use `press_copy_button` first. Code blocks in the native chat already copy (`SpotKind::Copy`), but their copied state paints the `✓` text glyph, not a Carbon icon. `docs/design-system.md` even records "the copied mark is the ✓ glyph, not a new Carbon icon"; that decision changes here, since the user asks for the Carbon check.

## How the fix works

The App already knows where every chat copy button is: `BlockLines::codes` (`CodeCopyHit`, line and columns counted from the block's first row) next to the rows the doc hands over. The fix carries those to the front end, gives them their own spot that wins over the row's Toggle, and routes the click to a new `ChatAction` that copies what the grid's button would.

```mermaid
flowchart LR
  A[BlockLines.codes] --> B[ChatBlock.copies: RowCopy]
  B --> C[SpotKind::RowCopy spot]
  C -->|click| D[ChatAction::CopyRow]
  D --> E[App: copy text + stamp CopyKey::NativeRow]
  E --> F[HostedChat.copied_row: button line]
  F --> G[desktop paints check over the button]
```

## Phase 1: a Carbon check mark icon

- Append `Icon::Checkmark` to `aura-ui/src/icon/mod.rs` after `TrashCan`: codepoint U+10F023, `hosted` "\u{10F023}" (one column), `fallback` "✓", `carbon_name` "checkmark", and add it to `Icon::ALL` (36).
- Add `["CHECKMARK", "checkmark"]` to `scripts/gen_carbon_icons.mjs` and the matching constant to `icon/carbon.rs`: Carbon 11.92.0's 32-unit path, fetched and checked, is `M13 24 4 15 5.414 13.586 13 21.171 26.586 7.586 28 9 13 24z`. Run the script if node and network are there, else add it by hand in the script's format and run rustfmt. Add `checkmark` to `assets/carbon/NOTICE.md`.
- Test in `icon/tests.rs`: appended at U+10F023, fallback `✓`, one column hosted, non-empty segments.

## Phase 2: copy buttons show the Carbon check

- In `aura-ui-widgets/src/components/copy_button.rs`, the copied contents become `ButtonContent::Icon(Icon::Checkmark)` and `ButtonContent::IconLabel(Icon::Checkmark, "Copied")`. The terminal still reads `✓` and `✓ Copied` (the fallback), widths are unchanged, and the desktop's grid (INFO headings, LOG tab, grid chat) now draws Carbon's check. Keep `COPIED_MARK` defined as `Icon::Checkmark.fallback()` so the export stays valid, and update the `ButtonContent::Mark` doc comment that names the copy check.
- Add a test: the hosted copied text holds `Icon::Checkmark.hosted()`. Fix tests that expected the hosted copied text as `✓` (for example `aura-desktop/src/shell/pointer/tests/menus.rs` line 56 checks `✓ Copied` in the desktop's hosted text; make it check `Copied` with the check's hosted glyph).

## Phase 3: the doc carries row copy buttons (aura-ui-terminal)

- In `view/chat/mod.rs` add a public `RowCopy { row: usize, column: u16, width: u16 }` and `ChatBlock::copies: Vec<RowCopy>`: the copy buttons drawn in a `BlockRole::Rows` block's `Element::Mono` rows, in the order of the App's hits, empty for other roles.
- Add `ChatAction::CopyRow { block: u64, index: usize }`.
- Add `HostedChat::copied_row: Option<RowCopied>`, with a public `RowCopied { block: u64, index: usize, button: Line<'static> }`: the row button that copied a moment ago and the button as the grid draws it copied, so the desktop paints the same thing the terminal shows.
- `renderer/chat_lines/doc/mod.rs`: `BlockSource` gains `copies: &'a [CodeCopyHit]`; `build_block` fills `ChatBlock::copies` through a small helper (`row_copies`) only for `BlockRole::Rows`, keeping `build_block` under 50 lines. `doc/source.rs` passes `&laid.codes`, and gets a `pub(crate) fn copies_of(&self, key: u64) -> &[CodeCopyHit]` for the App.
- Fix the other `BlockSource` and `ChatBlock`/`HostedChat` literals (doc tests' `source` helper; desktop `chat/fold/tests.rs`, `chat/select/tests.rs`, `chat/scroll/tests.rs`).

## Phase 4: the App copies and stamps it

- `app/copy_buttons.rs`: add `CopyKey::NativeRow(u64, usize)` and `copied_native_row(&self, theme) -> Option<RowCopied>`, which builds the button line from `CODE_COPY.with_copied(true).span(theme, self.host_icons(), Style::default())` while the key is within `COPIED_FLASH`. Turn `age_copied` from `#[cfg(test)]` into `#[doc(hidden)] pub fn` so the desktop's tests can end the flash without sleeping, as the repo rules ask for test helpers.
- `app/chat_hits.rs`: pull the `CopyText` to text-and-label part of `copy_code_at` into `fn copy_text_of(&self, text: &CopyText) -> Option<(String, &'static str)>` and use it from both paths.
- `app/host_chat.rs`: handle `ChatAction::CopyRow` in `chat_action` with `copy_chat_row(block, index)`: check the hosted block has that copy, take `copies_of(block)[index]`, queue its text and label (`"the boot log"` for a console), and `stamp_copied(CopyKey::NativeRow(block, index))`. It never touches `toggle_chat_block`. `hand_over_chat` sets `copied_row: self.copied_native_row(theme)`.
- Small consistency fix in `app/mouse.rs` `press_panel`: after `copy_code_at` copies, set `self.hover = self.hover_target(column, row)` as `press_copy_button` does, so the grid button stays lit under the pointer while it shows the check. Keep the file's line count the same.

## Phase 5: the desktop takes the click and shows the check

- `chat/hits.rs`: add `SpotKind::RowCopy { index }` and `ChatHit::RowCopy { block, index }`, whose `action` is `ChatAction::CopyRow`. In `hit_in`, a button other than a Toggle is matched before a Toggle, so a button drawn on a header row takes the click and the rest of the row still folds.
- `chat/code.rs` (block.rs is at 462 lines): add `Cursor::row_copy_spots(&mut self)`, one spot per `self.block.copies` entry at `left + column * cell_w`, `y + row * cell_h`, `width` cells by one row; `mono_rows` calls it in one line.
- `chat/code.rs`: `paint_copied` for a code block now draws `Icon::Checkmark` with `shapes::icon::icon_in` in the accent over the surface shade, instead of the `COPIED_MARK` text (drop that import). Add `mark_copied_row`: find the block's `RowCopy` spot, cover it with the palette's background and paint `RowCopied::button` through `paint::paint_cells` at the spot's left and top, as `paint_copied` does today. `mark_copied` takes both copied states, so `paint.rs` (483 lines) changes only the argument it passes in `draw_placed`.
- Hover stays as it is: the pointer over the button is a `RowCopy` hit, which `lights()` and shows the hand cursor; the click leaves `chat_hover` alone.

## Tests

- `aura-ui-terminal`, new `app/host_chat/copy_tests.rs` (`host_chat/tests.rs` has room but a file of its own keeps it clear): a hosted chat with a finished boot console. Its block has one `RowCopy` on row 0 at the button's columns. `chat_action(CopyRow)` queues the transcript with label `the boot log`, does not expand the console, and the next frame's `copied_row` holds the check's hosted glyph and `Copied`. After `age_copied(COPIED_FLASH)` and a tick/frame it is `None`.
- `aura-desktop`, new `shell/pointer/tests/native_copy.rs` (registered in `tests/mod.rs`; reuse `native` and `spot` from `native_chat.rs`, make its `click` `pub(super)`): add a finished boot console, find the `ChatHit::RowCopy` spot, click it. The effects are `[Effect::Copy(transcript)]`, the block's revision is unchanged, the painter is not folding, and `chat_view().copied_row` is set. A frame paints a cover quad over the button while copied and none after `age_copied`. A click elsewhere on the header row still folds it (revision moves).
- A `hits.rs` unit check (in desktop `chat/tests.rs` if it has room, else the new file): a Toggle spot spanning a row and a `RowCopy` spot inside it give `RowCopy` at the button and `Toggle` beside it.
- The existing `the_copy_button_copies_the_code` and native hover tests keep passing.

## Docs and changelog

- `docs/design-system.md`: replace the decision about the `✓` glyph with the Carbon `checkmark` (terminal fallback `✓`), and update the TASKS marks line that says "as the copied check does" and the native-chat copy decision to cover row copy buttons (`ChatBlock::copies`, `ChatAction::CopyRow`, `HostedChat::copied_row`, `CopyKey::NativeRow`).
- `docs/desktop-native-chat.md`: one line saying a copy button in a block's rows is its own spot and takes the click before the row's fold.
- `repos/aura-harness/changelog.d/<branch>.md`, named after the branch in use (currently `copy-button-in-chat-header-copy-check-ma-rus366.md`), under `##### Fixed` (header copy click copies and no longer folds) and `##### Changed` (Carbon check mark).

## Checks before shipping

From `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`, and `bash scripts/check_file_size.sh`. No dependency changes, so no hakari run. Then `git_ship`.

## What could go wrong

- RUS365 is changing the chat scroll area's layout at the same time; this plan touches `paint.rs` by one argument only and keeps away from `scroll/`, so a conflict should be small. If the queue reports one, pull main and resolve on this branch.
- Tests elsewhere that compare hosted copy-button text to `✓` will fail after Phase 2; they are updated, not the behaviour.
- The cover quad uses the palette background; on a block lit by a HISTORY jump flash the square under the check may show for the 2 s of the flash. That is acceptable and matches how code blocks cover with their shade.
