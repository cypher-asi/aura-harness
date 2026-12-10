---
name: Member row title click opens the agent
overview: In MEMBERS a member's first row is named by its task title; a click on that title opens the MemberCard dialog instead of the agent. Make it open the agent like the rest of the row, and move the card dialog to a click on the member's code.
created_at: 2026-12-10T16:49:44Z
author: 88034b09ab2c155d22de29e99f687fa02685caa54290a5806c59cc2391115edb
model: claude/claude-opus-5-5
machine: aura-rus832-8803
todos:
- id: route
  content: Route name clicks to open_channel_member; code click opens the card; drop ChannelMemberName
  status: pending
- id: tests
  content: Update terminal and desktop tests, add same-action test
  status: pending
- id: checks
  content: fmt, clippy, tests, file size check, changelog, ship
  status: pending
---

# Member row title click opens the agent

In MEMBERS a member's first row is named by its task title; a click on that title opens the MemberCard dialog instead of the agent. Make it open the agent like the rest of the row, and move the card dialog to a click on the member's code.

## Todos

- [ ] Route name clicks to open_channel_member; code click opens the card; drop ChannelMemberName
- [ ] Update terminal and desktop tests, add same-action test
- [ ] fmt, clippy, tests, file size check, changelog, ship

<!-- end of generated header: edit below -->

## Where the bug is

`App::click_channel_member` (`repos/aura-harness/crates/ui/aura-ui-terminal/src/app/apps/channels/side.rs`) sends a click on a member's name to `open_member_card`, which opens `Dialog::MemberCard`. Since rows are named by their task title (`aa7076f063`), that name is the task title with the agent's code next to it, so clicking a task's row opens a modal. The desktop draws the same terminal `App`, so the bug shows there too.

## Change

- A click on the name goes through `open_channel_member`, the same call as the rest of the row. The name stops being a link: `HoverTarget::ChannelMemberName` and `channel_member_name_at` are removed, along with the name's underline in `renderer/channel_side.rs`.
- The card dialog stays reachable. A click on the member's code opens it (`HoverTarget::ChannelMemberCode`). Hovering the code already shows the same card, and the code is already underlined as a link.
- Update the docs in `member_card.rs`, and the tests in the terminal (`member_card_modal.rs`, `member_card.rs`, `channel_side_toggle.rs`, `wheel_hover_drag.rs`) and the desktop (`shell/snapshot/member_card.rs`).

## Tests

- Terminal: clicking a member's title asks for the same switch and selects the same row as clicking elsewhere on the row, and opens no dialog. Clicking the code opens the card.
- Desktop: clicking the name opens the worker with no dialog. Clicking the code opens the card dialog, and Esc closes it.
