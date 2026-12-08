---
name: Reply to a chat message from its context menu
overview: Add a Reply item to the chat's right-click menu in the terminal UI and the desktop app. Picking it shows a reply card over the input; the next message the user sends carries a fixed markdown quote of the replied-to message that the agent reads, and the chat shows that quote compactly.
created_at: 2026-12-06T03:27:12Z
author: c848cdcaf12e2bbd08ef1d3a657a85a3c4624263b65013dc398355c4e7f7e79c
model: claude/claude-opus-5-5
machine: aura-rus564-c848
todos:
- id: reply-format
  content: Add aura_ui::reply (ReplyTo, wrap, split, body) with its format doc and tests
  status: pending
- id: app-routing
  content: Route channel mentions from reply::body in aura-app, with a test
  status: pending
- id: menu-item
  content: Add MenuItem::Reply and TextTarget::Chat { copy, reply }, plus ChatLineCache::reply_of
  status: pending
- id: reply-state
  content: Add app/reply state, card close click, and wrap the text in send_user_message
  status: pending
- id: card
  content: Draw the reply card as a zui component and place it in chat_column_rows
  status: pending
- id: compact-quote
  content: Render the compact quote in message.rs and doc/mod.rs; queue rows use the body
  status: pending
- id: desktop
  content: 'Desktop: ChatPainter::block_at, pass block to open_chat_text_menu, tests and golden'
  status: pending
- id: tests-goldens
  content: App tests and cell goldens for card, card over drawer, and compact quote
  status: pending
- id: docs-ship
  content: Update module docs, design-system, changelog; run gates; git_ship
  status: pending
---

# Reply to a chat message from its context menu

Add a Reply item to the chat's right-click menu in the terminal UI and the desktop app. Picking it shows a reply card over the input; the next message the user sends carries a fixed markdown quote of the replied-to message that the agent reads, and the chat shows that quote compactly.

## Todos

- [ ] Add aura_ui::reply (ReplyTo, wrap, split, body) with its format doc and tests
- [ ] Route channel mentions from reply::body in aura-app, with a test
- [ ] Add MenuItem::Reply and TextTarget::Chat { copy, reply }, plus ChatLineCache::reply_of
- [ ] Add app/reply state, card close click, and wrap the text in send_user_message
- [ ] Draw the reply card as a zui component and place it in chat_column_rows
- [ ] Render the compact quote in message.rs and doc/mod.rs; queue rows use the body
- [ ] Desktop: ChatPainter::block_at, pass block to open_chat_text_menu, tests and golden
- [ ] App tests and cell goldens for card, card over drawer, and compact quote
- [ ] Update module docs, design-system, changelog; run gates; git_ship

<!-- end of generated header: edit below -->

## How it works today

Both front ends run the same `App` (`crates/ui/aura-ui-terminal`). The desktop draws the chat body and the input itself from `HostedChat`. Every other row of the chat column, the to-do drawer included, is grid cells the terminal renderer draws.

- A right click in the grid's chat goes through `App::right_click` (`app/context_menu/text.rs`) and opens the text menu (`TextTarget::Chat(Option<ChatCopy>)`, Copy only). On the desktop, `shell/pointer/chat.rs::open_chat_menu` calls `App::open_chat_text_menu(column, row, selected)`. That is the only place a chat message has a context menu. Queued messages and to-dos use the dock menu, which is out of scope.
- The chat is built from blocks. A block's id is its first message's `version().0`, and channel posts get `POST_ID | seq` (`renderer/chat_lines/timeline.rs`). `ChatLineCache::block_at_row` maps a chat line to a block. `senders::sender_of` gives a block's author name, and `ChatLineCache` already holds the `Names` it needs.
- Enter goes to `submit` and then `send_user_message` (`app/keys/chat.rs`), which sends `UiEvent::UserMessage { text, .. }`. The app hands `text` to the agent as is. In a coordinator's chat, `route_user_message` (`aura-app/src/event_loop/channels/chat/mod.rs`) first reads `@mentions` from `text` and may post it to the channel.
- User messages are rendered as markdown twice, once in `renderer/chat_lines/message.rs` (grid lines) and once in `renderer/chat_lines/doc/mod.rs` (the desktop's `ChatDoc`). A `>` line becomes a quote in both: a bar in the grid and `Element::Quote` on the desktop.
- `renderer/column_rows.rs::chat_column_rows` lays out the column as chat, plan bar, to-do drawer, bench, queue, input and footer.

## Design: the reply travels inside the message text

The reply context is a fixed markdown head at the start of the message text. Carrying it in the text means every path keeps it without new protocol fields: the agent's prompt, a busy agent's queue, a channel post, a routed member's prompt and the saved history. It also reads naturally to a model. The format lives in a new module, `crates/ui/aura-ui/src/reply.rs`, so the app and the UI share one parser. Its module doc is the reference for the format:

```text
> Replying to RUS561 (2026-12-06 14:03 UTC):
> The merge queue is green; shipping the fix now.
> Second line of what they wrote…

What the user typed.
```

- `ReplyTo { author, at: Option<String>, quote }` builds the quote with `ReplyTo::new`. Before quoting, it removes any reply head the original message had, so quotes never nest. It cuts the text to at most 12 lines and 600 characters, at a character and word boundary, and ends a cut with `…`. If the cut leaves a code fence open, it closes it.
- `ReplyTo::wrap(body)` writes the head shown above. The time is UTC (`YYYY-MM-DD HH:MM UTC`), formatted by the UI, so `aura-ui` gains no chrono dependency. Without a time the head reads `> Replying to X:`. Blank quoted lines are a bare `>`.
- `split(text) -> Option<Replied>` returns the author, time, quote lines and body. It only recognizes the exact head at the very start of the text. `body(text)` returns the user's own words, or the whole text when there is no head.
- In `route_user_message` and `parse_member_mentions`, mentions are read from `reply::body(text)`, so an `@code` inside the quote never routes the message. The UI's `routed_members` does the same, because the UI reads mentions from the user's raw text before the head is added.

## Terminal UI and desktop: the menu, the card and the send

**Menu.** `TextTarget::Chat` becomes `Chat { copy, reply: Option<Box<ReplyTo>> }`. The quote is built when the menu opens, so later changes to the chat cannot change what was picked. `MenuItem::Reply` reads "Reply" and comes before Copy, in `text.rs`, `dock.rs` labels and the `mod.rs` doc list. It is offered only on a block that is a message. That covers the user's messages and posts, the agent's replies, members' posts and inbox messages. It excludes step groups, shell runs, diffs, boot consoles, notices, errors, plan cards and the TERMINAL tab. A new `ChatLineCache::reply_of(key, messages, posts)` in `renderer/chat_lines/reply_source.rs` rebuilds the shown list the same way `chat_doc` does, finds the run whose id is `key`, and returns the author (`sender_of`), the time (`timestamp_ms`, formatted in UTC) and the text. In the grid, `right_click` finds the block from `areas.chat_text`, `chat.first_line` and `block_at_row`. `open_chat_text_menu` gains a `block: Option<u64>` argument. The desktop passes the block under the pointer from a new `ChatPainter::block_at(point)` in `aura-desktop/src/chat/paint.rs`, which mirrors `mark_at`'s lookup in `shown`.

**State.** The new module `app/reply/` (`mod.rs` plus `tests.rs`) holds `PendingReply { agent_id, reply }` on the `App`. It provides:

- `start_reply`, which also gives focus back to the input.
- `cancel_reply`.
- `shown_reply()`, which returns the reply only when its agent is the chat on screen, the input is visible and the chat is not in terminal mode.
- `take_reply_for(agent_id)`.

A reply belongs to the chat it was picked in. Switching chats hides it and switching back shows it again. Picking Reply in another chat replaces it.

**Sending.** In `send_user_message`, images, mentions and channel links are worked out from the raw text as today. Then `take_reply_for(agent_id)` wraps the text. The wrapped text goes into the `UiEvent`, into the message shown or queued, and into the routed-members branch. `/plan` sends through the same path, so it carries the reply too. Other slash commands, builds, review answers and terminal commands leave the card in place. Input history keeps the raw text.

**Card.** The card is a zui component of the renderer, `renderer/reply_card/`, laid out as `mod.rs` (height, excerpt and hit areas), `view.rs` (nodes) and `style.rs` (rules). It is painted with the chrome's `Scene`, so `zui_only` passes with no allowlist entry. It is a rounded `card_border` round `card_fill` card, like the hover cards:

```text
╭──────────────────────────────────────────────╮
│ ↩ Replying to RUS561                       ✕ │
│ The merge queue is green; shipping the fix…  │
╰──────────────────────────────────────────────╯
```

"Replying to" is muted, the author is bold text, and the excerpt is the quote's first non-blank line in muted, cut with `…`. The close button is the standard `Button` with `Icon::Close` and its hover fill. Its area goes on `App` areas, and a left click on it calls `cancel_reply`. This is hooked from the click dispatch in a file with room, not `mouse.rs`, which is at 499 lines. On the desktop the click reaches it through the grid as other cell buttons do.

**Placement.** `chat_column_rows` gives the card its rows, taken after the queue, bench and plan rows and before the input's extra rows and the drawer. The card sits directly above the drawer when the drawer is shown, and otherwise directly above the input. The function returns the card's `Rect` alongside the seven rows, so the existing index users (`render_input_stack`, `input_slot`, `PanelThemes`) do not change. The module doc is updated.

**Compact quote in the chat.** A new `renderer/chat_lines/reply_quote.rs::shown(content) -> Cow<str>` rewrites a user message's reply head into one escaped markdown quote line, `> ↩ **RUS561** · first line of the quote…`, cut to 100 characters, then a blank line and the body. It is used in both `message.rs` and `doc/mod.rs`, so the grid and the desktop show the same quote with no new `Element`. It applies only to user messages and user posts, never to agent text.

**Queue panel.** `renderer/queue_panel/rows.rs` shows a queued reply's headline from `reply::body`, and its detail reads `your reply to RUS561`.

## Decisions

- The reply goes in the text, as the markdown head above, not as a new protocol field. This way history, queues, channel posts and member prompts all carry it.
- Quotes are cut at 12 lines and 600 characters, and nested quotes are removed.
- The card shows only for the chat the reply was picked in.
- The close button is the only way to cancel. Esc keeps its current meanings.
- Reply is offered only on chat messages. Steps, notices, the TERMINAL tab, queued messages and to-dos do not get it.
- Mentions are routed only from the user's own words.

## Tests

- `aura-ui` `reply` unit tests, table-driven: wrap and split round-trip, no time, the line and character cut, an open fence closed, a nested head removed, text that is not a reply, and a user's own `>` line that is not read as a head.
- `aura-app`: a quoted `@code` does not route the message, and one in the body does.
- `app/reply/tests.rs`:
  - A right click on an agent reply, a user message and a channel post offers Reply. Steps, notices and the TERMINAL tab do not.
  - Picking Reply shows the card, and Enter sends `UserMessage` with the head and clears the card.
  - A busy agent's queued message carries the head.
  - The close button cancels the reply.
  - A slash command keeps the card.
  - Another agent's chat neither shows nor sends the reply.
- Cell goldens through `golden_tests::check_in("reply", ..)`: the card over the input, the card over an open to-do drawer, a hosted card, and the compact quote in the chat.
- Desktop:
  - `shell/pointer/tests/native_reply.rs`: a right click on a native message offers Reply, the card shows, a click on its close button cancels, and sending carries the head.
  - A pixel golden of the compact quote in `chat/golden_tests.rs`.

## Shipping

The work starts with `git_start_task` and pulls main before shipping, because RUS561 (context menu items), RUS560 (zui menus) and RUS543 (drawer padding) work nearby. A changelog entry goes in `repos/aura-harness/changelog.d/<branch>.md`, and `docs/design-system.md` gets a short **Reply card** entry. Before `git_ship`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, the tests of `aura-ui`, `aura-ui-terminal`, `aura-app` and `aura-desktop`, and `scripts/check_file_size.sh`.
