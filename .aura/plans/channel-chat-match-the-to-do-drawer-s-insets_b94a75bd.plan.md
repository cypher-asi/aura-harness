---
name: 'Channel chat: match the to-do drawer''s insets'
overview: Give a channel's chat (the open channel's coordinator chat) the to-do drawer's left and right insets, full width with no cap or centering, while an agent's own chat keeps its padded, capped, centered column. The desktop follows automatically because it paints the chat in the grid's text column.
created_at: 2026-12-06T02:19:21Z
author: af6e4f9b366713293d97a1e54df00f05e34479496232374f63d39b494c52e792
model: claude/claude-opus-5-5
machine: aura-rus543-af6e
todos:
- id: start
  content: Start the task branch with git_start_task
  status: pending
- id: inset-enum
  content: Add TextInset to text_area.rs with the Channel inset from ROW_INSET and document the decisions
  status: pending
- id: wire
  content: Pick TextInset in render_chat_panel from coordinated_channel()
  status: pending
- id: unit-test
  content: Add the table-driven unit test for Terminal, Agent and Channel insets
  status: pending
- id: render-test
  content: Add renderer/tests/channel_chat_insets.rs comparing the chat with the to-do drawer and an agent chat
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, tests of aura-ui-terminal and aura-desktop, and the file-size check
  status: pending
- id: ship
  content: Write the changelog entry and git_ship
  status: pending
---

# Channel chat: match the to-do drawer's insets

Give a channel's chat (the open channel's coordinator chat) the to-do drawer's left and right insets, full width with no cap or centering, while an agent's own chat keeps its padded, capped, centered column. The desktop follows automatically because it paints the chat in the grid's text column.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Add TextInset to text_area.rs with the Channel inset from ROW_INSET and document the decisions
- [ ] Pick TextInset in render_chat_panel from coordinated_channel()
- [ ] Add the table-driven unit test for Terminal, Agent and Channel insets
- [ ] Add renderer/tests/channel_chat_insets.rs comparing the chat with the to-do drawer and an agent chat
- [ ] Run fmt, clippy -D warnings, tests of aura-ui-terminal and aura-desktop, and the file-size check
- [ ] Write the changelog entry and git_ship

<!-- end of generated header: edit below -->

## How it works today

The desktop draws the terminal UI's grid, and paints the chat natively inside the text column the grid laid out (`HostedChat::text`, read by `aura-desktop/src/chat/paint.rs` via `pixels_of(view.text, ..)`). So the horizontal insets of both front ends come from one function: `terminal_text_area` in `crates/ui/aura-ui-terminal/src/renderer/chat_panel/text_area.rs`. For the chat it insets 2 columns (1 when narrow), caps the text at `MAX_CHAT_WIDTH` (110), takes `CHAT_NARROW_PERCENT` (17%) off and centers it. `chat_column` then takes the avatar gutter (`AVATAR_GUTTER`, 6) off the left.

In a channel, the to-do drawer (`renderer/todo_drawer`, the coordinator's TO-DO list) sits under the chat body in the same column of borders: its rows are inside the same side borders and start after the design system's `ROW_INSET` (1 column, `aura_ui::design::ROW_INSET`, re-exported as `crate::components::ROW_INSET`), leaving the same blank before the right border. The composer's chat prompt already starts at `area.x + 1 + ROW_INSET` (`renderer/input/mod.rs`), so it already lines up with the drawer and needs no change; it is outside the chat's padded column anyway.

A channel's chat is on screen exactly when `App::coordinated_channel()` is `Some` (the open channel's coordinator is the active agent). A channel member's own chat has another active agent, so it stays an agent chat.

## The change

In `text_area.rs`, replace the `terminal: bool` parameter of `terminal_text_area` with a small enum, `TextInset { Terminal, Agent, Channel }`:

- `Terminal` keeps `pad_sides(area)`.
- `Agent` keeps today's inset, cap, narrowing and centering, unchanged.
- `Channel` returns the body inset by `ROW_INSET` on each side, full width, no cap and no centering. The avatar gutter still comes off its left in `chat_column`, so avatars start in the drawer's icon column, like a messaging app. The inset comes from the shared `ROW_INSET` token, converted with `u16::try_from(..).unwrap_or(1)` as `input/mod.rs` does, not a new number.

In `chat_panel/mod.rs` (`render_chat_panel`), pick `Terminal` when the terminal pane shows, `Channel` when `app.coordinated_channel().is_some()`, else `Agent`, and pass it to `terminal_text_area`. Everything downstream (`set_chat_width`, `chat_column`, the hand-over to the desktop, empty and waiting states) already uses `padded`, so it follows. `chat_text_column` (plans and records opened over the chat) keeps `Agent`; that is a deliberate scope limit, recorded in the module doc. No zui or composer code is touched, and the running-tool rows are not restructured.

The module doc of `text_area.rs` records the decisions: the channel chat matches the to-do drawer's `ROW_INSET`, full width, to read like a messaging app; agent chats keep the reading column; views over the chat keep the agent column; the terminal UI and the desktop share this one function, so the terminal UI gets the same inset with no separate code.

## Tests

- A table-driven unit test in `text_area.rs`: for a 140-column body, `Channel` gives `x + ROW_INSET` and `width - 2 * ROW_INSET`; `Agent` gives today's hard-coded centered column (inset 2, cap 110, 17% narrower, centered), so a regression in agent chats fails; `Terminal` gives `pad_sides`.
- A rendered test in a new `renderer/tests/channel_chat_insets.rs` (registered in `renderer/tests/mod.rs`): open `#zode` on its coordinator (as `sender_links.rs` does), load a message and a to-do list (`UiCommand::SetTodos` with an item in progress), render at 140 columns, and assert that the avatar's first column (header x minus `AVATAR_GUTTER`) equals the to-do item's icon column (its text x minus `ICON_COLUMNS + ICON_GAP`), and that the chat text column's right edge equals the drawer's right border minus `ROW_INSET`. Then the same app showing an agent's own chat (a member's chat, or the app outside CHANNELS) keeps the narrower centered column.

## Checks and shipping

Run from `repos/aura-harness`: `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop` (the desktop's chat tests read the grid's column), and `bash scripts/check_file_size.sh`. Fix any existing test that pinned the old channel column. Add a changelog entry in `repos/aura-harness/changelog.d/<branch suffix>.md`, then `git_ship`.
