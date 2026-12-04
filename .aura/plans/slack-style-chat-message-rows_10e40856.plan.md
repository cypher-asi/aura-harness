---
name: Slack-style chat message rows
overview: 'Draw the desktop''s native chat like Slack: each run of messages from one sender opens with a 36px rounded avatar in a gutter left of the text, a header line with the sender''s name in bold and the time in smaller grey text, and the body (and any steps or attachments) starting at the name''s left edge.'
created_at: 2026-12-04T19:04:14Z
author: 712e297ff2fda54d504ddad26945948f78a3bb6c69be8ea0e1a66551b8e35ed9
model: claude/claude-opus-5-5
machine: aura-rus384-712e
todos:
- id: doc-senders
  content: Add doc/senders.rs (Heading, grouping rules), Heading in BlockSource/Kept, revision mixing, Element::Header.user
  status: pending
- id: agent-label
  content: Pass the chat's agent label from App::build_chat_doc into ChatLineCache::chat_doc
  status: pending
- id: gutter
  content: AVATAR_GUTTER, hosted_column in text_area.rs, HandOver/HostedChat gutter in render_chat_panel
  status: pending
- id: desktop-header
  content: 'New chat/header.rs: avatar, bold name, small baseline-aligned time, time_label, min block height'
  status: pending
- id: desktop-wire
  content: Pen.gutter, drop user band, Kept frame/reach, select text parts, fold arrow offset
  status: pending
- id: tests
  content: Sender grouping, gutter, time_label/initial/avatar paint tests; fix moved-row tests
  status: pending
- id: docs
  content: Decision entry in docs/desktop-native-chat.md and changelog.d fragment
  status: pending
- id: verify
  content: fmt, workspace clippy, tests for aura-ui-terminal and aura-desktop, file-size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Slack-style chat message rows

Draw the desktop's native chat like Slack: each run of messages from one sender opens with a 36px rounded avatar in a gutter left of the text, a header line with the sender's name in bold and the time in smaller grey text, and the body (and any steps or attachments) starting at the name's left edge.

## Todos

- [ ] Add doc/senders.rs (Heading, grouping rules), Heading in BlockSource/Kept, revision mixing, Element::Header.user
- [ ] Pass the chat's agent label from App::build_chat_doc into ChatLineCache::chat_doc
- [ ] AVATAR_GUTTER, hosted_column in text_area.rs, HandOver/HostedChat gutter in render_chat_panel
- [ ] New chat/header.rs: avatar, bold name, small baseline-aligned time, time_label, min block height
- [ ] Pen.gutter, drop user band, Kept frame/reach, select text parts, fold arrow offset
- [ ] Sender grouping, gutter, time_label/initial/avatar paint tests; fix moved-row tests
- [ ] Decision entry in docs/desktop-native-chat.md and changelog.d fragment
- [ ] fmt, workspace clippy, tests for aura-ui-terminal and aura-desktop, file-size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How the chat is drawn today

The desktop app draws the chat itself, in pixels. Code: `crates/surface/aura-desktop/src/chat/`. Each frame, the terminal UI's `App` hands it a `ChatDoc` of blocks, each a list of elements (`aura-ui-terminal/src/view/chat/mod.rs`). The doc is built in `renderer/chat_lines/doc/` from the line cache's blocks. Only two kinds of block get an `Element::Header { sender, at_ms }`: a coordinator's text reply in a channel chat (`@ CO1 · 14:05`, all grey), and a channel post (its author, no time). `chat/block.rs` paints that header as one grey line. The user's messages sit on a rounded band (`Pen::band`), and every block's text starts at the left edge of the column (`HostedChat::text`).

Steps, diffs and shell runs are `Element::Mono` rows. The grid laid them out in cells at the column's width, and the desktop paints them cell by cell. So any indent the desktop adds by itself would cut off the right end of those rows. The column has to be narrowed where the grid lays the rows out, not just in the painter.

This change is for the desktop only. The terminal UI can't draw a 36px avatar, so its grid chat keeps its current `@ CO1 · 3m ago` headers.

## Who gets a header: grouping by sender

The doc decides who each block is from. A new `renderer/chat_lines/doc/senders.rs` holds the rules, which are close to Slack's message groups:

- The user's messages and the user's channel posts are from `You`.
- A channel post from an agent is from its author label (`RE36` or `RE36 ↩`).
- An inbox message folded into rows is from its sender, the code before the comma in `aura_ui::inbox::sender` (`RE36` for `RE36, Reviewer`). If it has no sender, it is from `Inbox`.
- The agent's text replies and its step, diff, shell and boot rows are from the chat's agent. That is the active agent's code, or its name if it has no code (new `App::chat_sender_label` in `app/host_chat.rs`, using `known_agent`). In a coordinator's channel chat this is the coordinator's code, as today.
- Harness notices and errors have no sender. They never get a header and never break a group.

A block gets a header when its sender differs from the last sender that headed a group. So a turn reads as one `You` group, then one agent group that holds all of the agent's steps and replies. The header goes on the first block of the group even when that block is a run of steps, so steps never sit under the user's name. The time is the first message's `Message::timestamp_ms()`. Posts now show a time too.

Implementation details:

- `BlockSource::header` becomes `Option<Heading>`, where `Heading { sender, at_ms, user }` derives `Hash` and `PartialEq`. `ChatLineCache::chat_doc` gains an `agent: &str` argument and works out the headings as it walks the runs. The grid's `laid.header` is no longer read for the doc.
- `Element::Header` gains `user: bool`, so the desktop can colour the user's avatar differently.
- Whether a block has a header depends on the block before it. So `DocBuilder` keeps each block's heading in `Kept` and builds the block again when it changes. `ChatBlock::revision` mixes the heading's hash into the source revision, so the desktop's per-revision quad cache never paints a stale header.
- `build_block` puts the `Element::Header` first for `Rows` blocks as well as text blocks.

## Room for the avatar: a gutter in the column

`view::chat` gets `pub const AVATAR_GUTTER: u16 = 6` (columns), and `HostedChat` gets `gutter: u16`. Six cells fit at every font size, because the cell is 0.6 em wide and 1.3 em tall: a 2-line avatar is about 4.3 cells, plus a 1-cell gap.

In `renderer/chat_panel/mod.rs`, when the chat is hosted and not the terminal pane, a new `hosted_column(padded)` in `text_area.rs` takes the gutter off the column's left. If the column would end up narrower than 30 columns, it takes no gutter. The rows are laid out, and handed over, in that narrowed column. `HandOver` gets a `gutter` field, and `hand_over_chat` sets `HostedChat::gutter`. Scrolling, the scrollbar and the waiting screen keep the full `padded` column. The App still scrolls by grid rows mapped onto each block's pixel height, so the scroll anchor is unaffected.

## Painting the row in the desktop

A new module, `chat/header.rs`, paints `Element::Header`:

- **Avatar.** The side is `min(2 × line, gutter − cell_w)`, which is 36px at the default 14pt. It is a rounded square (radius about 22% of the side) at `pen.left − pen.gutter`, top-aligned with the name line. Its fill comes from a fixed palette of 8 mid-tone colours, picked by an FNV hash of the sender (with ` ↩` removed), and it carries a white initial. The user's avatar uses the theme accent with `selected_text` ink. The initial is the sender's first alphanumeric character, uppercased, set in bold Sans at 0.45 × the side and centred on the square using its baseline. It has no selection spot. No avatar is drawn when the gutter is 0.
- **Name.** Bold Sans at prose size in `colors.text`, as part 0. Its selection spot is trimmed to the name's width, as `list` trims a list mark's.
- **Time.** Muted Sans at 0.8 × prose size, one cell after the name, baseline-aligned with the name through `RichLine::baseline`, as part 1. The format follows the screenshot's 12-hour clock: `12:58 PM` for today, `Nov 26, 12:58 PM` for another day, and `Nov 26 2023, 12:58 PM` for another year. A pure `time_label(at, now)` does the formatting and has tests. It replaces `chat::time_of` and `block::header_text`.
- **Block height.** A block that opens with a header is at least as tall as its avatar. `Pen::block` checks for this, so it still holds when only a streaming reply's open end is painted again.
- **Body.** It starts on the line under the name, at the same left edge, because `pen.left` is now the narrowed column.

Other files change to match:

- `chat/block.rs`: drops the user's band and its inset, since every message is now the same kind of row. The `Header` arm calls `self.header(..)`. `Pen` gets `gutter: f32`, set in `chat/paint.rs` from `view.gutter × cell_w` (one line; the file stays at 500 lines).
- `chat/kept.rs`: `Kept::frame` adds the gutter, so a gutter change paints blocks again. A `Kept::reach()` helper widens the jump flash to cover the avatar, used in `paint.rs`'s `flash` without adding lines.
- `chat/select/text.rs`: a header gives two parts, the name and the time joined by a space. Copy then matches what is painted.
- `chat/fold.rs`: the fold arrow is looked up on the block's first `Mono` element, not only element 0. Its row's top comes from `Painted::starts`, so a group of steps that opens a group still turns its arrow and skips the right cell.
- The gap between blocks stays at `space.gap` (one cell height, about 18px at the default size). That is close to Slack's 16px between groups.

## Tests

- `doc/senders.rs` tests: a user message, a reply and steps give `You` then one agent header. Agent steps before the first reply carry the agent's header. A notice in the middle neither heads nor breaks a group. Posts get the author and a time. An inbox fold gets its sender. A block's revision changes when its heading appears or goes. One existing `outline` match in `doc/tests.rs` gains `..`.
- `aura-ui-terminal` hosted tests: the handed-over column is 6 columns narrower than the grid column and `gutter == 6`. A narrow panel gets `gutter == 0`.
- `aura-desktop` `chat/header.rs` tests: `time_label` for today, another day and another year; `initial` and the stable colour pick; and a painted chat where the avatar quad lies left of the text column inside the body, is about 36px at 14pt, and the name's spot starts at the column's left. The band test at the end of `chat/tests.rs` becomes this avatar test. Existing fold, selection and pointer tests are updated wherever rows moved down by the header line.
- The CPU-raster snapshot `shell/snapshot/native_chat.rs` still runs. It now shows a `You` row and an agent row with avatars.

## Finishing

Update `docs/desktop-native-chat.md` with a short decision entry for the Slack-style rows (grouping, gutter, no user band, 12-hour time). Add `repos/aura-harness/changelog.d/slack-style-chat-message-rows-rus384.md` (Changed). In `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop` and `bash scripts/check_file_size.sh`, then ship with `git_ship`. The current branch `aura/slack-style-chat-message-rows-rus384` is already fresh off main and named for this task, so it is used as is.

## Decisions

- Group by sender only, with no time window. Slack also splits a group after a pause, but agent turns can run for many minutes, and repeating the header mid-turn would add noise.
- The user's messages lose their band and become rows like every other sender's, as in Slack.
- Times use Slack's 12-hour clock with AM/PM, as in the screenshot, although other parts of the app use 24-hour times.
- Agents are named by their code, as headers and posts already are. Avatars show one initial on a colour picked from the name, because agents have no pictures.
- The terminal UI is unchanged. The "APP" badge, mentions, reactions and day dividers are out of scope.
