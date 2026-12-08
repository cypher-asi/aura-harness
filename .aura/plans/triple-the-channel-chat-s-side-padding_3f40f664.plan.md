---
name: Triple the channel chat's side padding
overview: Inset a channel's chat by three columns a side instead of one, in the shared grid layout that both the terminal UI and the desktop app draw from. Then update the tests, the docs and only the goldens this changes.
created_at: 2026-12-06T08:47:52Z
author: 73fe9b271dea1227567e5e46633197caf515781190702bae1d6565b135c4be01
model: claude/claude-opus-5-5
machine: aura-rus615-73fe
todos:
- id: inset
  content: Add CHANNEL_INSET (3 x ROW_INSET, 1 below 40 columns) in text_area.rs and update its docs
  status: pending
- id: unit-tests
  content: Update text_area.rs unit tests and channel_chat_insets.rs for the new inset
  status: pending
- id: run-tests
  content: Run aura-ui-terminal and aura-desktop tests; fix channel-column assertions
  status: pending
- id: goldens
  content: Re-record only failing goldens and verify diffs are the chat column's horizontal inset only
  status: pending
- id: docs
  content: Update STYLEGUIDE side padding bullet and add changelog.d entry
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, file-size script, then git_ship
  status: pending
---

# Triple the channel chat's side padding

Inset a channel's chat by three columns a side instead of one, in the shared grid layout that both the terminal UI and the desktop app draw from. Then update the tests, the docs and only the goldens this changes.

## Todos

- [ ] Add CHANNEL_INSET (3 x ROW_INSET, 1 below 40 columns) in text_area.rs and update its docs
- [ ] Update text_area.rs unit tests and channel_chat_insets.rs for the new inset
- [ ] Run aura-ui-terminal and aura-desktop tests; fix channel-column assertions
- [ ] Re-record only failing goldens and verify diffs are the chat column's horizontal inset only
- [ ] Update STYLEGUIDE side padding bullet and add changelog.d entry
- [ ] fmt, clippy -D warnings, file-size script, then git_ship

<!-- end of generated header: edit below -->

## How it works today

There is one place that sets the chat's left and right padding for both front ends: `crates/ui/aura-ui-terminal/src/renderer/chat_panel/text_area.rs`. `render_chat_panel` picks a `TextInset` there. When the open channel's coordinator is on screen it picks `TextInset::Channel`, and `channel_text_area` takes the design token `ROW_INSET` (1 column) off each side. That lines the chat up with the to-do drawer's rows (RUS543). After that, `chat_column` takes the 6-column avatar gutter off the left, and only if at least 30 columns are left.

The desktop has no chat padding of its own. It paints the chat in the column the grid hands over (`HostedChat::text`, and `pixels_of(view.text)` in `aura-desktop/src/chat/paint.rs`). So changing `channel_text_area` changes both UIs. The input box, the to-do drawer and views opened over the chat (which use `chat_text_column`, the agent's column) do not read this inset, so they stay as they are.

## The change

- Add a constant to `text_area.rs`: `CHANNEL_INSET`, three times `ROW_INSET`, which is 3 columns a side. Use it in `channel_text_area` and keep the guard that leaves the area's columns alone when the area is too narrow.
- **Narrow panels (terminal-only decision):** a channel chat body under 40 columns keeps `ROW_INSET` (1 column), the same breakpoint the agent's `chat_inset` uses. Without this, a 40-column body would drop below the 30-column minimum and lose its avatar gutter. At a normal width the full three columns cost only 4 more columns of text, so the terminal gets the tripled value as asked.
- **Alignment with the to-do drawer (decision):** the drawer is its own panel and is also used under agent chats, where it already does not line up with the reading column. So it keeps its `ROW_INSET`, and a channel's avatars now start two columns right of the drawer's icon column. Tripling the drawer as well would change a shared row token for every list.
- Update the module's Decisions doc comment, the doc on `terminal_text_area` and the `TextInset::Channel` doc to say "three times the drawer's row inset" rather than "the to-do drawer's insets".

## Tests

- In `text_area.rs` unit tests, change the `TextInset::Channel` case in `each_text_inset_keeps_its_columns` to `31 + 3`, width `140 - 6`. Add a case to the narrow test: a 30-column channel body keeps one column a side, and a sliver keeps everything.
- In `renderer/tests/channel_chat_insets.rs`, rewrite `a_channels_chat_lines_up_with_its_to_do_drawer` as `a_channels_chat_is_inset_three_times_the_drawers_rows`. It asserts that the padded column starts `3 * ROW_INSET` past the drawer's left border plus one, that it ends the same distance before the right border, and that the avatar is still drawn at `padded.x`. Update the module doc. The two agent tests stay as they are.
- Run `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`. Fix any other test that hard-codes a channel chat's columns. This change is under RUS599's aura-ui-terminal test work, so only touch assertions about the channel chat's column.

## Goldens

Re-record only the goldens that fail. For terminal cell goldens, rerun the failing test with `AURA_UPDATE_GOLDENS=1`; for desktop PNGs, use `AURA_DESKTOP_BLESS=1`. Check each re-recorded cell golden with `git diff`: every changed row must be the same text moved two columns right inside the chat column, or wrapped earlier because the column is 4 columns narrower. Nothing outside the chat body may change. For a PNG, compare the old and new images and confirm only the chat body's text moved. Any other difference means something is wrong and must be investigated, not blessed.

## Docs and changelog

- `crates/ui/aura-ui-terminal/STYLEGUIDE.md`, the **Side padding** bullet: add that a channel's chat is the body less 3 columns a side (1 below 40 columns), full width, not capped or centered.
- `docs/design-system.md` has no chat-spacing entry (its token table lists `ROW_INSET` as a row token only), so per the brief it is left unchanged.
- Add a new `repos/aura-harness/changelog.d/channel-chat-triple-side-padding-rus615.md` under "### Changed".

## Checks and shipping

From `repos/aura-harness`, run `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, the two crates' tests including the `zui_only` scan in `aura-desktop`'s `tests/it`, and `bash scripts/check_file_size.sh`. Then `git_ship`.
