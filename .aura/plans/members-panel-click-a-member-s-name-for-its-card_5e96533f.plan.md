---
name: 'Members panel: click a member''s name for its card in a modal'
overview: In a channel's MEMBERS panel, a click on a member's name opens that member's info card in a modal over the chat area instead of opening the agent. The modal is drawn from the same card code as the hover popover. A click anywhere else on the row still opens the agent.
created_at: 2026-12-06T01:54:49Z
author: 58115f38aa646ff102025964b3ef666760e375d8d5579ae6c3f2b93a935f4b86
model: claude/claude-opus-5-5
machine: aura-rus532-5811
todos:
- id: branch
  content: Start the task branch and merge latest main (RUS519/RUS531 work)
  status: pending
- id: target
  content: Add HoverTarget::ChannelMemberName, channel_member_name_at, hover order and click routing
  status: pending
- id: underline
  content: Add ListItem.name_underlined and light the name in channel_side member_hover
  status: pending
- id: dialog
  content: Move AppState to app_state.rs; add Dialog::MemberCard, ModalLayer state, open/close, keys and wheel
  status: pending
- id: render
  content: Extract card_of; draw the MEMBER modal in the chat area from card_lines
  status: pending
- id: tests
  content: Add member_card_modal tests, fix name-click tests, wheel/modals dialog lists, desktop test
  status: pending
- id: docs
  content: Update module docs, STYLEGUIDE MEMBERS paragraph, changelog.d entry
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, crate tests, file-size check; git_ship
  status: pending
---

# Members panel: click a member's name for its card in a modal

In a channel's MEMBERS panel, a click on a member's name opens that member's info card in a modal over the chat area instead of opening the agent. The modal is drawn from the same card code as the hover popover. A click anywhere else on the row still opens the agent.

## Todos

- [ ] Start the task branch and merge latest main (RUS519/RUS531 work)
- [ ] Add HoverTarget::ChannelMemberName, channel_member_name_at, hover order and click routing
- [ ] Add ListItem.name_underlined and light the name in channel_side member_hover
- [ ] Move AppState to app_state.rs; add Dialog::MemberCard, ModalLayer state, open/close, keys and wheel
- [ ] Extract card_of; draw the MEMBER modal in the chat area from card_lines
- [ ] Add member_card_modal tests, fix name-click tests, wheel/modals dialog lists, desktop test
- [ ] Update module docs, STYLEGUIDE MEMBERS paragraph, changelog.d entry
- [ ] Run fmt, clippy -D warnings, crate tests, file-size check; git_ship

<!-- end of generated header: edit below -->

## How it works today

The desktop app draws the terminal UI's grid, so all of this work goes in `crates/ui/aura-ui-terminal` (under `repos/aura-harness`). Each member in MEMBERS takes two rows. The first row is the icon column, then the name (`channel_member_label`: the permanent agent, such as `rust-engineer`), then the code at the right end. The second row is what the member is doing.

Hover targets are worked out in `hovered_side_panel` (`app/processes/mod.rs`). The code is `HoverTarget::ChannelMemberCode`, which underlines the code and opens the hover card (`renderer/member_card.rs`). Everything else on the row is `HoverTarget::ChannelMemberRow`. A click goes to `click_channel_member` (`app/apps/channels/side.rs`): the fold marker folds or unfolds the member, a heading folds its section, and anything else calls `open_channel_member`.

The card's content comes from `aura_ui::member_card::MemberCard`, plus the HUD's todos, queue and usage, turned into lines by `card_lines`. The Context dialog already shares its lines between a hover card and a modal in the same way (`renderer/modals/context.rs`), so this change follows that pattern.

## The name as its own click target

- Add `HoverTarget::ChannelMemberName(usize)` in `app/hit_targets.rs`. Add it next to `ChannelMemberCode` in `hover_pane` and `kind_of` (`app/panel_input.rs`, as an item row), and in `hovers_link` (`app/chat_links.rs`) so the desktop shows the hand pointer, as it does for links.
- Add `App::channel_member_name_at` in `app/apps/channels/member_card.rs`. It applies the same checks as `channel_member_code_at`: the member's first row, and only members that can have a card (`card_member`), so headings, archived members and programmed rows are left out. The name starts at `ROW_INSET + depth * (AURA_WIDTH + 2) + AURA_WIDTH + 1`, the layout `channel_fold_marker_at` already relies on. It runs for the label's display width and stops before the code's columns.
- In `hovered_side_panel`, try the code first, then the name, then the row.
- In `click_channel_member`, check in this order: the fold marker, then the name (which opens the card modal), then the row (which opens the agent, as today).

## Underlining the name like a link

- Add `name_underlined: bool` to `ListItem` (`view/item.rs`), defaulting to false. In `name_line`, when it is set, patch the cell's name style with `design::link_style(.., true)`, the underline the code already gets. The content-face mark on that style is cleared to the normal underline colour before painting, so the underline is drawn in the text colour.
- `member_hover` in `renderer/channel_side.rs` returns three flags (lit, code, name). The name flag sets `name_underlined`, and the row stays lit as before.

## The modal

- Add `Dialog::MemberCard` in `app/modal.rs`, with `AppState::ShowingMemberCard`, and add it to `Dialog::ALL`. `app/mod.rs` is already at the 500-line limit, so move the `AppState` enum into a new `app/app_state.rs`, re-exported as before.
- `ModalLayer` keeps `member_card: Option<String>`, the member's agent id, so the modal stays on the same member when indices shift. `close_dialog` clears it.
- Add `App::open_member_card(index)` and `App::member_card_member()` (the member, looked up by id in the open channel) in `app/apps/channels/member_card.rs`.
- Keys and pointer follow the existing dialogs. In `modal_key` (`app/keys/mod.rs`) it joins Help, Plan and MergeEntry under `help_key`: the arrows and page keys scroll, and Escape or any other key closes. In `wheel_dialog` it scrolls by `help_scroll`. `modal_mouse` already closes on a press outside the box or on the close button.
- Rendering goes in a new `renderer/modals/member_card.rs`, wired into `render_modal_layer`. It uses the standard `components::Modal` titled `MEMBER`, with a close button and `with_notice`. Its screen is the chat panel (`app.areas.chat`, falling back to the frame), so the backdrop and box sit inside the chat area and MEMBERS stays visible. It scrolls when the card is longer than the room, as `merge_entry.rs` does. Once the member has left the channel, the body says `No longer in this channel`.

## Sharing the card with the popover

Pull `card_of(app, member) -> MemberCard` out of `renderer/member_card.rs::render`. It holds the HUD lookup for todos, queue and `usage_of`. The popover and the modal both call `card_of` and `card_lines`, so the two cannot drift apart. RUS519 is making the popover's stats, including the VM cost, update live. Merge main before starting and again before shipping. Any live hook they add (a redraw while the card shows, or a cost source) should key off `card_of`, or a shared "a member card is shown" check that the modal also satisfies.

The modal uses `components::Modal`, the frame every non-form dialog shares. When RUS531 moves that frame onto zui, this modal moves with it. Nothing here duplicates zui pieces.

## Tests

- A new `renderer/tests/member_card_modal.rs`, registered in `renderer/tests/mod.rs`:
  - The pointer on the name gives `ChannelMemberName(1)`, underlines every cell of the name and not the code, and lights the row.
  - A click on the name opens `Dialog::MemberCard` with the card's text. The box sits inside `areas.chat`, the active agent does not change, and no switch is asked for.
  - Escape closes the modal, a press outside it closes it, and the close button closes it.
  - A queue change while the modal is open shows in it.
  - A click on the second row, on the code, or past the name opens the agent, with no dialog.
  - A programmed row's name has no name target.
  - A subagent's name is hit at its indented column.
- Update the existing tests that clicked on a name to open an agent (`app/tests/channel_member_chat.rs` at columns 88 and 8) so they click off the name. Also update `renderer/tests/member_card.rs` line 202, which now expects `ChannelMemberName(1)`, and fill `Dialog::MemberCard` in `app/tests/wheel_every_list/mod.rs` and `renderer/tests/modals.rs`.
- In `aura-desktop/src/shell/snapshot/member_card.rs`, add a test that goes through the pointer: a click on the name shows the card text in the grid and Escape takes it away, and a click on the status row opens the agent.

## Docs and changelog

Update the module docs in both `member_card.rs` files and the MEMBERS paragraph in `STYLEGUIDE.md` (around line 785) to say that the name is a link opening the card as a modal over the chat. Add `repos/aura-harness/changelog.d/<branch>.md`.

## Checks

From `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop --lib member_card`, and `bash scripts/check_file_size.sh`. Then ship with `git_ship`.

## Decisions

- **Placement:** the modal is placed in the chat panel's area, not the whole window, as the request said. It still looks and behaves like the app's other dialogs.
- **Title:** the modal is titled `MEMBER`. The card's own first line already says the code and agent.
- **Keys:** the arrows scroll the card, and Escape or any other key closes it, as with the merge entry dialog.
- **Rows without a card:** archived members and programmed rows have no card, so a click on their name keeps today's behaviour.
