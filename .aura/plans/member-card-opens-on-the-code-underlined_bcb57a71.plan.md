---
name: Member card opens on the code, underlined
overview: In a channel's MEMBERS panel, the member card opens when the pointer is on the member's code (slug, e.g. RUS433) at the right end of its row, not on its name. The code is underlined while the pointer is on it, in the terminal and the desktop.
created_at: 2026-12-05T20:13:00Z
author: e17149af72f218b08883fc18a0a3ebd37ad8b80ef583965b5bfa7bb0dc68251e
model: claude/claude-opus-5-5
machine: aura-rus474-e171
todos:
- id: start
  content: git_start_task 'member card on code hover'
  status: pending
- id: widgets
  content: 'AgentRowEnd: code_underlined, code_columns, code_spans; end_spans uses code_spans; unit tests'
  status: pending
- id: terminal-app
  content: Rename HoverTarget to ChannelMemberCode; app-side channel_member_code/code_width; channel_member_code_at hit-test
  status: pending
- id: terminal-render
  content: ListItem.code_underlined; channel_side lights row and underlines code; renderer delegates to app
  status: pending
- id: tests
  content: Update terminal member_card, channel_side_toggle, wheel_hover_drag tests and desktop snapshot member_card test
  status: pending
- id: docs
  content: Update design-system.md, STYLEGUIDE.md, module docs; add changelog.d entry
  status: pending
- id: checks
  content: fmt, clippy -D warnings, crate tests, check_file_size.sh; git_ship
  status: pending
---

# Member card opens on the code, underlined

In a channel's MEMBERS panel, the member card opens when the pointer is on the member's code (slug, e.g. RUS433) at the right end of its row, not on its name. The code is underlined while the pointer is on it, in the terminal and the desktop.

## Todos

- [ ] git_start_task 'member card on code hover'
- [ ] AgentRowEnd: code_underlined, code_columns, code_spans; end_spans uses code_spans; unit tests
- [ ] Rename HoverTarget to ChannelMemberCode; app-side channel_member_code/code_width; channel_member_code_at hit-test
- [ ] ListItem.code_underlined; channel_side lights row and underlines code; renderer delegates to app
- [ ] Update terminal member_card, channel_side_toggle, wheel_hover_drag tests and desktop snapshot member_card test
- [ ] Update design-system.md, STYLEGUIDE.md, module docs; add changelog.d entry
- [ ] fmt, clippy -D warnings, crate tests, check_file_size.sh; git_ship

<!-- end of generated header: edit below -->

## What the code does today

The only member popup in the app is the `MemberCard` in a channel's MEMBERS side tab. `App::channel_member_name_at` in `crates/ui/aura-ui-terminal/src/app/apps/channels/member_card.rs` turns the cells of the name (`rust-engineer`) on a member's first row into `HoverTarget::ChannelMemberName(index)`. `hovered_channel_member_card` opens the card for that target, and `renderer/member_card.rs` draws it. The rest of the row, including the code at its right end (`RowEnd::Code`, drawn by `end_spans` in `aura-ui-widgets/src/components/list_row.rs` as one `"{code} "` span), is `HoverTarget::ChannelMemberRow`, which lights the row without the card.

Chat message headers don't open a card. There the name is a link to the agent's chat, and agent codes in prose are links underlined under the pointer. The desktop paints MEMBERS from the same `ListItem` view (`paint/panels.rs`, `PaneView::draw`), so cell styling done in the shared row reaches the desktop too. The card has no keyboard or focus behaviour. It is pointer-only, so there is no focus path to keep.

My reading of COO2's brief matches the code. In MEMBERS the slug is the member's code. The code becomes the hover target, the name only lights the row, and the code is underlined while the pointer is on it. The Kernel panel's MEMBERS and the chat are left as they are. I'm not adding a hand cursor, because the name had none before. The swarm view (RUS471) and the text input and context menu (RUS472) are not touched.

## Underline and hit area in the shared row end

The underline follows the design system's link rule: `design::link_style(rest, hovered)` adds `Modifier::UNDERLINED` in the text's own colour, here the code's `cell.time` gray. That matches how a chat agent code underlines in its secondary gray. The desktop brush paints it with `theme::underline_thickness`, the same as every grid underline.

In `aura-ui-widgets/src/components/agent_row.rs`, `AgentRowEnd` gets:

- A private `code_underlined: bool`, false in every constructor, set by `const fn with_code_underlined(self, bool) -> Self`.
- `code_columns(&self, width: usize) -> Option<Range<usize>>`: the columns of the code's own text, without the trailing space, on a row `width` wide. These are `width - 1 - text_width(code) .. width - 1`. It returns `None` with no code column (`code_width == 0`, which also covers a row too narrow for the code) or no code. Hit-testing and drawing then come from one place, as `agent_button_at` already does for buttons.
- `code_spans(&self, style: Style) -> Vec<Span<'static>>`. At rest it returns the single `code_cell()` span exactly as today, so every existing row draws byte-for-byte the same. While underlined it returns the code in `link_style(style, true)` followed by a plain `" "`. It is empty with no code column.

`end_spans` in `list_row.rs` replaces its four code lines with `spans.extend(end.code_spans(fill.fg(cell.time)))`. That file is at 483 lines, so it must not grow.

## Wiring it in the terminal UI

- In `view/item.rs`, `ListItem` gets `pub code_underlined: bool` (false in `ListItem::new`), and `laid_out` chains `.with_code_underlined(self.code_underlined)` onto the end.
- In `app/hit_targets.rs`, rename `HoverTarget::ChannelMemberName` to `ChannelMemberCode` and update its doc: the code of a listed member on its first row opens the card and lights the row. Rename it in `app/panel_input.rs` (both arms) and `app/processes/mod.rs` (`.map(HoverTarget::ChannelMemberCode)`, still tried before `ChannelMemberRow`).
- In `app/apps/channels/member_card.rs`:
  - Move the renderer's `member_code` logic into `App::channel_member_code(&self, member) -> Option<&str>` (the member's own code, else its definition's abbreviation from `self.definitions()`).
  - Move `channel_archive::code_width` into `App::channel_member_code_width(&self) -> usize` (the widest code over the open channel's members and archived members).
  - Replace `channel_member_name_at` with `channel_member_code_at`. It checks the first-row and `card_member` conditions as before, builds `AgentRowEnd::definition(rows.width, (code, code_width))` and tests `code_columns(width)` against `column - rows.x`. Update the module and method docs from "name" to "code".
- In `renderer/channel_side.rs`, `member_code` and `channel_archive::code_width` become one-line delegates to the app methods. `member_item` lights the row for `ChannelMemberRow | ChannelMemberCode` and sets `code_underlined` only for `ChannelMemberCode(index)`. `member_item` is at the 50-line clippy limit, so put the hover match in a small helper, such as `member_hover(app, index) -> (bool, bool)`. The file is at 462 lines and must stay under 500.
- Update the doc comment of `renderer/member_card.rs` (it says "on its name").

## Tests

- In `aura-ui-widgets` `agent_row.rs` unit tests:
  - Table-driven `code_columns` cases: `MQ` and `RUS376` in a 6-wide column end one column before the edge, and there is `None` with no code column, no code, or a row too narrow.
  - `code_spans` at rest equals the single `code_cell()` span with no underline. Underlined, the code span has `UNDERLINED` in its own colour and the trailing space doesn't.
- In `aura-ui-terminal` `renderer/tests/member_card.rs`, switch the helpers to hover codes (`RUS433`, `REV1`, `FIN1`, `TTL1`) and rename the tests. Assert that:
  - the pointer on `RUS433` gives `ChannelMemberCode(1)` and opens the card.
  - every cell of `RUS433` is `UNDERLINED`, and the space after it and the name are not.
  - the pointer on the name gives `ChannelMemberRow(1)` with the card shut and the code not underlined.
  - the second row and leaving the window close the card.
  - programmed rows still have no card.
- In `renderer/tests/channel_side_toggle.rs`, the name now hovers as `ChannelMemberRow(1)`. In `app/tests/wheel_hover_drag.rs`, rename the variant.
- In the desktop `shell/snapshot/member_card.rs`, swap the roles: `on_code` opens the card (keep `same_both_ways`), `on_name` doesn't, and leaving the window closes it. While on the code, assert through `h.shell.shown_row(y)` that the code's cells carry `Modifier::UNDERLINED` and the name's don't.

## Docs and changelog

- In `docs/design-system.md`, update the Decisions bullet on `HoverTarget::ChannelMemberName`: the code's cells open the card and are underlined by `link_style` while the pointer is on them.
- In `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (around line 770), update the paragraph to say the pointer on the member's code lights the row, underlines the code and opens the card, and that the name and second row light the row without it.
- Add `repos/aura-harness/changelog.d/member-popup-on-slug-hover-underlined-rus474.md` with a `##### Changed` entry.

## Checks

Run these from `repos/aura-harness`:

- `cargo fmt --all`
- `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-widgets agent_row`
- `cargo test -p aura-ui-terminal` (at least the `member_card`, `channel_side_toggle`, `wheel_hover_drag` and `agent_codes` tests)
- `cargo test -p aura-desktop member_card`
- `bash scripts/check_file_size.sh`

Then ship with `git_ship`.
