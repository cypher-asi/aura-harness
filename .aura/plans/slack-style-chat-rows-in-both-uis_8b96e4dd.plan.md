---
name: Slack-style chat rows in both UIs
overview: 'Give every message group in the chat (user, coordinator, any agent or member post) one Slack-style row in the desktop and the terminal UI: an empty rounded-border avatar box on the left, a header line with the author''s name in the chat''s primary text color and the clock time in secondary, and the body below aligned with the name. The grouping is worked out once in the terminal''s line cache and handed to the desktop through the doc.'
created_at: 2026-12-04T19:27:05Z
author: 712e297ff2fda54d504ddad26945948f78a3bb6c69be8ea0e1a66551b8e35ed9
model: claude/claude-opus-5-5
machine: aura-rus384-712e
todos:
- id: merge-main
  content: Commit the main merge (plan card, paint/marks.rs) and confirm it builds
  status: pending
- id: clock
  content: clock_time and clock_time_changes in aura-ui-widgets relative_time.rs with tests
  status: pending
- id: senders-cache
  content: Move senders.rs to chat_lines, 10 min window, user name; headings on Stale and revision; set_senders from App with signed-in user or You
  status: pending
- id: terminal-header
  content: Layout::put_header draws name and clock time for every headed block; drop the author label, user frame, user band and the chat's user prompt
  status: pending
- id: doc-from-cache
  content: chat_doc reads headings from BlockLines; drop the agent arg and the doc's revision mixing
  status: pending
- id: terminal-avatar
  content: Gutter for the grid chat too; chat_panel/avatars.rs draws the 4x2 box beside headed blocks, the smooth-scroll row included
  status: pending
- id: desktop-avatar
  content: 'Desktop: empty rounded-border placeholder avatar, regular-weight name in text, shared clock time'
  status: pending
- id: tests
  content: Row layout tests for user, coordinator and member in both UIs; grouping tests; fix moved tests
  status: pending
- id: docs
  content: design-system.md, STYLEGUIDE, desktop-native-chat.md decision 27, changelog
  status: pending
- id: verify
  content: fmt, clippy -D warnings, tests, file-size check
  status: pending
- id: ship
  content: Pull main, git_ship on this branch, report to COO2
  status: pending
---

# Slack-style chat rows in both UIs

Give every message group in the chat (user, coordinator, any agent or member post) one Slack-style row in the desktop and the terminal UI: an empty rounded-border avatar box on the left, a header line with the author's name in the chat's primary text color and the clock time in secondary, and the body below aligned with the name. The grouping is worked out once in the terminal's line cache and handed to the desktop through the doc.

## Todos

- [ ] Commit the main merge (plan card, paint/marks.rs) and confirm it builds
- [ ] clock_time and clock_time_changes in aura-ui-widgets relative_time.rs with tests
- [ ] Move senders.rs to chat_lines, 10 min window, user name; headings on Stale and revision; set_senders from App with signed-in user or You
- [ ] Layout::put_header draws name and clock time for every headed block; drop the author label, user frame, user band and the chat's user prompt
- [ ] chat_doc reads headings from BlockLines; drop the agent arg and the doc's revision mixing
- [ ] Gutter for the grid chat too; chat_panel/avatars.rs draws the 4x2 box beside headed blocks, the smooth-scroll row included
- [ ] Desktop: empty rounded-border placeholder avatar, regular-weight name in text, shared clock time
- [ ] Row layout tests for user, coordinator and member in both UIs; grouping tests; fix moved tests
- [ ] design-system.md, STYLEGUIDE, desktop-native-chat.md decision 27, changelog
- [ ] fmt, clippy -D warnings, tests, file-size check
- [ ] Pull main, git_ship on this branch, report to COO2

<!-- end of generated header: edit below -->

## Where this starts

This builds on my queued branch `aura/slack-style-chat-message-rows-rus384` (PR #541). The queue bounced that PR on conflicts with main's plan card (`doc/mod.rs`) and its move of `flash` to `paint/marks.rs`. I've already merged main twice and resolved both conflicts. The work goes on on this same branch, as the queue asked, so the PR lands the finished feature instead of the earlier version: filled avatars with initials, desktop only.

The previous version already has the pieces below. This task reworks them.
- The doc groups blocks by sender (`doc/senders.rs`).
- `Element::Header { sender, at_ms, user }` exists.
- A 6-column avatar gutter (`AVATAR_GUTTER`, `HostedChat::gutter`, `hosted_column`) is narrowed off the chat column.
- The desktop paints the header in `chat/header.rs`.

## One grouping for both UIs

Grouping moves from the doc into the terminal's line cache, so both UIs read the same headers.
- `senders.rs` moves from `chat_lines/doc/` to `chat_lines/`.
- `ChatLineCache::update` walks the runs with `Senders` and puts each block's `Heading` on its `Stale`. The heading is hashed into the block's revision, so a header that appears or goes lays the block out again. The doc and the desktop then see a new revision too, which replaces the doc's separate `revision_with` mixing.
- `Layout::put_header` draws the heading as line 0 for every headed block: user, agent replies and rows, posts and inbox messages. This replaces both the `@ CO1 · 3m ago` header and the bare post author label.
- `BlockLines.header` keeps the sender, the time and the `user` flag. `chat_doc` reads it back as before (`Header::source`), so the `agent` argument I added to `chat_doc` goes away.

Who a block is from:
- The user's messages and the user's posts are from the signed-in zOS user's name (`App::user()`, as the header bar shows it). With nobody signed in, the fallback is `You`.
- An agent's post is from its author label (`RE36`, `RE36 ↩`). Any member's post therefore gets the row with no extra work, including the agent posts another member is building.
- An inbox message folded into rows is from its sender's code.
- The agent's replies, steps, diffs and boot consoles are from the chat's agent: the coordinator's label in its channel chat, else the agent's code, else its name.
- Harness notices are from nobody. They never head a group and never break one.

`ChatLineCache::set_senders(agent, user)` replaces `set_sender`. It clears the cache when either name changes. `App::chat_line_cache` sets both.

Grouping rule: a block opens a new group when its sender differs from the open group's sender, or when it comes more than 10 minutes (`GROUP_WINDOW`) after the group's last message. Slack uses about 5 minutes. 10 keeps an agent's turn under one header through ordinary tool runs, while a long silence still gets a fresh header.

## The header line

- **Name:** the author's name in `theme.colors.text`, the chat's primary text tier. In the theme, `primary` is the color for text sitting on a fill, so it isn't used here. The name is regular weight, because the STYLEGUIDE says nothing is bold. This drops the bold name from the previous version.
- **Time:** the time in `theme.colors.secondary`, one gap after the name. It is a clock time like Slack's: `12:58 PM` today, `Nov 26, 12:58 PM` earlier this year, `Nov 26 2023, 12:58 PM` before that.
- **Shared format:** a new `clock_time(at, now)` and `clock_time_changes(at, now)` in `aura-ui-widgets/src/components/relative_time.rs` are used by both UIs. The desktop's own `time_label` goes.
- **Updating:** the terminal's existing header refresh keeps the label current. It now changes only at local midnight, when today's time gains its date.

## The user's messages

In the chat, the user's messages get the same row:
- The frame around them goes: `frame_user_block`, `USER_FRAME_ROWS`, `user_band.rs` and its `user_rows`.
- The `→ ` prompt goes from the chat's user messages. The input row keeps its prompt.
- The text stays `foreground`, which the STYLEGUIDE gives to the user's own words.
- `BlockLines.user` stays, for "sent to the top".
- On the desktop, the band was already removed in the earlier version.

## Terminal UI: the avatar box

The gutter now applies to the grid's chat too, not only when hosted. `chat_column` calls `hosted_column` whenever it isn't the terminal pane, so every row is laid out right of the gutter, and links, copy buttons and images keep their own positions. Narrow columns still keep no gutter.

The avatar is the closest whole-cell match to a square, 4 columns by 2 rows, in the theme's border glyphs (`faint`). It is `╭──╮` over `╰──╯` with rounded borders, and the theme's corners otherwise:

```text
╭──╮  RUS384  12:58 PM
╰──╯  Fixed the parser and pushed it.
```

`VisibleRows` records the on-screen rows of each headed block's first two rows, and a new `chat_panel/avatars.rs` draws the box in the gutter at the column's left minus `AVATAR_GUTTER`. The smooth-scroll row below the view gets the same treatment. A hosted chat blanks the body after this, and the desktop draws its own avatar.

## Desktop: the placeholder avatar

`chat/header.rs` draws the avatar as an empty square, two prose lines on a side (36 px at 14 pt), with corners rounded at about 22%. It has a 1 px border in `faint` and is left empty: one rounded quad in `faint`, then one in the chat's background 1 px inside it. `ChatColors` gains `background`. The initial, the name hash and the colour palette go. The name is set regular weight in `text`, and the time is smaller in `muted`, on the name's baseline. A headed block is at least as tall as the avatar.

## Tests

- **Grouping, terminal crate:** a turn is one user group then one agent group. Notices don't break a group. A gap past the window opens a new header. The user is named by the signed-in name or `You`. Posts and inbox messages name their sender. A changed heading changes the revision.
- **Terminal UI row layout (new renderer test):** a coordinator's channel chat with a user message, a coordinator reply and a member post, drawn to a `TestBackend`. For each author: `╭──╮` and `╰──╯` in the gutter on the header row and the row under it, the name at the column's left, the time after the name, and the body on the next row at the name's column.
- **Desktop row layout (paint test):** the same three authors. For each: an avatar quad 36 px square at the gutter's left, top-aligned with the name; the name's spot at the column; the time to the right of the name; the body below the name at the same left edge.
- **Shared clock format:** a table-driven test of today, this year, another year and the midnight change.
- **Existing tests:** those that expect `→ `, the user frame, the `@ CO1 · 3m ago` header or the old column are updated.

## Docs

- `docs/design-system.md`: a "Message row" entry under Components and a Decisions entry covering the gutter, the avatar box, the colors, grouping and its window, the user's name fallback and the clock format.
- STYLEGUIDE, The Chat Column: the row in both UIs, replacing the **User messages** prompt and frame lines and the native chat's band sentence.
- `docs/desktop-native-chat.md`: decision 27 rewritten to match.
- The changelog entry is updated.

## Checks and ship

`cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`, and the file-size check. Then pull main again and `git_ship` on this branch.

## Decisions

- **Branch:** the work goes on on the same branch and PR as the earlier version, because the queue asked for a fix there.
- **User name:** the signed-in zOS user's name, else `You`.
- **Grouping:** by sender, with a 10 minute window. Notices are transparent.
- **Colors:** the name in `text`, regular weight; the time in `secondary` (`muted`).
- **Time format:** a 12-hour clock, with the date on another day. It is the same in both UIs.
- **Avatars:** the terminal avatar is a 4×2 box in the theme's corners and `faint`. The desktop avatar is a 36 px rounded square with a 1 px `faint` border, empty.
- **User messages:** in the chat, the frame and the `→ ` prompt go, and the text keeps `foreground`.
- **Gutter:** 6 columns in both UIs, and none below 30 columns of text.
