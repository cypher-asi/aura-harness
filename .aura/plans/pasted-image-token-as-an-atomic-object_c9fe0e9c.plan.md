---
name: Pasted image token as an atomic object
overview: 'Make the `[image N]` / `[file N]` tokens in the compose box one object in both front ends: drawn in the accent, opened by a click, deleted, stepped over and selected whole, and kept in step with the ATTACHED strip. All editing rules live in the shared terminal `App`, so the desktop and the terminal get them together.'
created_at: 2026-12-04T19:19:20Z
author: ee58dc37771a4e3ead299bf71cb8127502a53e4c1b01fd8054b5baee5bcfbaf5
model: claude/claude-opus-5-5
machine: aura-rus390-ee58
todos:
- id: branch
  content: Start the task branch and merge main; check whether RUS386's image viewer landed
  status: pending
- id: atoms
  content: Add line_edit/atoms.rs (snap, nearest_edge, cover) and edit_line_around; atom-aware edit_selected
  status: pending
- id: tokens
  content: 'Add images/tokens.rs: live tokens, prune-when-live, input_token_at, open_input_token, click_input_token; extract open_pending_image'
  status: pending
- id: wire-app
  content: Wire edit_input, input_selection, delete_input_selection, set_input_cursor, move_cursor_line, remove_attachment (all occurrences)
  status: pending
- id: accent
  content: Add design::attachment_token role; live-chip styling in prose_spans/chat_spans; update existing span tests
  status: pending
- id: term-click
  content: Record terminal token cell areas (renderer/input/tokens.rs, InputDrawn, ChatView) and click them in press_input
  status: pending
- id: desktop-click
  content: 'Desktop: PaintedRow struct with chips, chip_at, press_input_token in button_down, hand cursor over tokens'
  status: pending
- id: tests
  content: Write the terminal app, renderer and desktop tests for colour, backspace/delete, cursor, selection, click
  status: pending
- id: docs
  content: Update design-system.md (role and decision), attachments.md, and add the changelog fragment
  status: pending
- id: verify-ship
  content: Run fmt, clippy -D warnings, crate tests and the file-size script, then git_ship
  status: pending
---

# Pasted image token as an atomic object

Make the `[image N]` / `[file N]` tokens in the compose box one object in both front ends: drawn in the accent, opened by a click, deleted, stepped over and selected whole, and kept in step with the ATTACHED strip. All editing rules live in the shared terminal `App`, so the desktop and the terminal get them together.

## Todos

- [ ] Start the task branch and merge main; check whether RUS386's image viewer landed
- [ ] Add line_edit/atoms.rs (snap, nearest_edge, cover) and edit_line_around; atom-aware edit_selected
- [ ] Add images/tokens.rs: live tokens, prune-when-live, input_token_at, open_input_token, click_input_token; extract open_pending_image
- [ ] Wire edit_input, input_selection, delete_input_selection, set_input_cursor, move_cursor_line, remove_attachment (all occurrences)
- [ ] Add design::attachment_token role; live-chip styling in prose_spans/chat_spans; update existing span tests
- [ ] Record terminal token cell areas (renderer/input/tokens.rs, InputDrawn, ChatView) and click them in press_input
- [ ] Desktop: PaintedRow struct with chips, chip_at, press_input_token in button_down, hand cursor over tokens
- [ ] Write the terminal app, renderer and desktop tests for colour, backspace/delete, cursor, selection, click
- [ ] Update design-system.md (role and decision), attachments.md, and add the changelog fragment
- [ ] Run fmt, clippy -D warnings, crate tests and the file-size script, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The desktop's compose box doesn't edit text itself. The terminal UI's `App` (`crates/ui/aura-ui-terminal`) holds the draft (`InputState.text`, `cursor_pos`, `selection`) and the waiting attachments (`input.images`, each a `PendingAttachment` with a label and an optional preview). The desktop forwards keys to it, calls `App::set_input_cursor` when the text is clicked (`shell/pointer/chat.rs`), and paints the rows the App hands over (`HostedInput`, `chat/input.rs`). A row's `chips` are the spans the terminal renderer underlined.

Pasting an image or dropping a file inserts a chip string (`insert_chip`). From then on it's plain text. `edit_line` (`app/line_edit/mod.rs`) deletes and moves one character at a time. `prose_spans` (`renderer/input/spans.rs`) underlines any `[image N]` pattern in the foreground colour, whether or not an image is behind it. Attachments only drop out of `input.images` when the next one is attached (`prune_images`), so an image whose chip was half-deleted comes back if you retype the chip. The ATTACHED strip's remove button already takes the chip out of the text (`remove_attachment`), but only its first occurrence. The compose box has no undo.

## The token model

A **live token** is an occurrence in the draft of the chip of a pending attachment. Images and files are treated alike, so file chips get the same behaviour. A typed `[image 7]` with no attachment behind it stays plain text. Tokens are live only while the input holds the chat draft. They aren't live while the attach-path prompt has set the draft aside (`attach_draft`) or a queued message is being edited (`editing_queued`). This stops those other texts from editing, or dropping, the draft's images.

A new module, `app/images/tokens.rs`, holds the App side:

- `input_tokens()` returns each live token's byte range, kind and label, sorted.
- `input_token_at(chars)` returns the label of the image token covering a character. The desktop uses it for hover and clicks.
- `open_input_token(chars)` opens that image and does nothing while a modal is up. `click_input_token(column, row)` does the same for the terminal, using the cell areas the renderer recorded.
- A prune helper drops attachments whose token is gone, but only while tokens are live. It runs after every text-changing edit, so a token and its preview leave together. A retyped chip doesn't bring an image back.
- In `images/mod.rs`, the compose-preview branch of `open_image_at` becomes `open_pending_image(label)`. A token click and a thumbnail click then share one viewer entry point.

## Atomic editing

A new `app/line_edit/atoms.rs` holds the rules, as pure functions over byte ranges ("atoms"):

- `snap(target, from, atoms)` moves a target that lands inside an atom to the atom's far edge, in the direction of travel.
- `nearest_edge(at, atoms)` puts a click or an Up/Down move on the closer edge.
- `cover(range, atoms)` grows a range to take in every atom it cuts.

`edit_line` gains a sibling, `edit_line_around(.., atoms)`; `edit_line` itself passes no atoms, so other line editors are unchanged. Inside it:

- The cursor is first moved out of any atom.
- Each key's target goes through `snap`. One Backspace after a token, or one Delete before it, then removes the whole token. Left and Right step over it, word moves and word deletes treat it as one word, and Ctrl+U and Ctrl+K already cover whole tokens.
- Typing always lands at a token's edge.
- `edit_selected` in `line_select.rs` takes the atoms too and grows the selected range with `cover` before it deletes or replaces it.

How the App uses these:

- `App::edit_input` passes `input_tokens()` as the atoms and runs the prune on `LineEdit::Changed`.
- `input_selection()` returns the covered range, so the selection shown, copied, cut and deleted always holds whole tokens.
- `delete_input_selection()` (used by delete, cut and typing or pasting over a selection) also prunes.
- `set_input_cursor` (the desktop click) and `move_cursor_line` (Up/Down) snap with `nearest_edge`.
- `remove_attachment` (the strip's remove button) removes every occurrence of the chip, not just the first.

## Accent colour

A new colour role, `attachment_token(theme)`, goes in `ui/aura-ui-widgets/src/design.rs`. It is the accent (`theme.colors.success`), the same role `button_done` and `agent_link_style` use. `prose_spans` and `chat_spans` take a list of live chip strings. A token on it is styled with the role plus the underline that marks a chip for the desktop. A pattern not on it is plain text. `plan()` in `renderer/input/mod.rs` passes the App's live chips for the chat prompt and an empty list for the other prompts. The desktop paints a span's colour as given (`ChatColors::term`), and its palette's accent is the same theme colour, so the desktop token is accent text on the chip shade. The existing renderer tests that call `chat_spans` and `prose_spans` (`renderer/tests/channels.rs`, `input_overlays.rs`) get the new argument.

The role goes in the colour-role table of `docs/design-system.md`, with a Decisions bullet. The intro of `docs/attachments.md` is updated too.

## Clicking a token

**Desktop.** In `chat/input.rs`, `PaintedRow` becomes a small struct that also keeps each row's chip byte ranges. `InputPainted::chip_at(point)` returns the input character where the chip under the point starts. It reuses a `typed_chars` helper factored out of `char_at`, so text being composed isn't counted. In `shell/pointer/chat.rs`, `press_input_token(at)` asks the App to open the token. `button_down` in `shell/pointer/mod.rs` tries it before `press_input_text`; when it opens, the press is consumed and the cursor doesn't move. `cursor.rs` shows the hand over an image token, through `over_input_token()`.

**Terminal.** The terminal draws its own text, so `render_text` records the cells of each live image token. A new `renderer/input/tokens.rs` maps character ranges onto the wrapped rows; a token wrapped across two rows gets two cells. This happens only when it isn't hosted; when hosted the desktop's pixels differ. `InputDrawn.tokens` goes through `show_input` to a new `ChatView.input_token_areas`. `press_input` in `app/mouse.rs` (495 lines, so one added line only) calls `click_input_token`.

**Viewer.** Both front ends open the image through `open_pending_image`, the same path a click on the compose preview takes. Before building, merge main. If RUS386's full-size viewer has landed, route `open_pending_image` through its entry point. If it hasn't, keep today's `open_image` (`DetailView::Image`) and say so in the report.

## Decisions

- **Numbering.** Labels stay stable: removing `[image 1]` leaves `[image 2]` as it is, and the next paste takes one past the highest live label. Text is never rewritten under the user, and every token keeps naming the image it named. This matches the existing "numbering restarts once chips are gone" test. The message sends exactly the attachments whose tokens are in the text (`take_images`, unchanged).
- **File chips.** `[file N]` chips get the same atomicity and colour. A click opens only images.
- **Undo.** Neither the App nor the desktop has undo in the compose box, so there's nothing to keep together. The report says so.
- **Hover.** The terminal gets no hover state for tokens. The desktop shows the hand cursor.

## Tests

- `app/line_edit/atoms.rs` unit tests, table-driven: snapping both ways, nearest edge, covering a range, and Backspace/Delete/Left/Right/Ctrl+W/Alt+D around atoms through `edit_line_around`.
- `app/tests/image_tokens.rs` (registered in `app/tests/mod.rs`):
  - One Backspace after a token, and one Delete before it, each remove the token and its preview; `attached_images` and `pending_previews` agree.
  - Left and Right step over the token, and so does Ctrl+Left.
  - Select-all then Backspace removes the tokens and their images, and Ctrl+X does too.
  - The remove control takes every occurrence of the token out of the text.
  - Several pastes with text before, between and after them: the message sends exactly the images left.
  - Stable numbering, and a retyped chip doesn't bring its image back.
  - `set_input_cursor` inside a token snaps to an edge.
  - `open_input_token` opens a `DetailView::Image`.
  - Tokens aren't live during the attach-path prompt.
- `renderer/tests/input_tokens.rs` (registered): the token's cells are drawn in `theme.colors.success`, and a typed dead chip isn't; a left press on a token cell opens the image.
- `renderer/input/tokens.rs` unit tests for wrapped tokens.
- `aura-ui-widgets` design test for the role.
- Desktop `shell/pointer/tests/native_tokens.rs` (registered):
  - The token's glyphs are painted in the accent.
  - A press on the token opens the image without moving the cursor.
  - Backspace from the window removes the token and its strip thumbnail.
  - The hand cursor shows over the token.

## Shipping

Build on a fresh task branch (`git_start_task`). Write `repos/aura-harness/changelog.d/<branch>.md` (Changed). From `repos/aura-harness`, run `cargo fmt`, then `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, then `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`, then `bash scripts/check_file_size.sh`. Then `git_ship`.
