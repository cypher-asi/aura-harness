---
name: Sender and time header on coordinator messages
overview: Put a subtle `@ CO1 · 3m ago` header line above each coordinator reply and each agent post in a channel's chat, with the relative time ticking live from the cached chat lines, redrawing only when a visible label actually changes.
created_at: 2026-12-02T05:32:05Z
author: 2dbb48ab653997adc342bd7fc9733b8995e3382c69ac386699c327bd2a5afe85
model: claude/claude-opus-5-5
machine: aura-rus222-2dbb
todos:
- id: fmt-time
  content: Add short_relative_time and short_relative_time_changes with cut-off tests in aura-ui-widgets
  status: pending
- id: msg-ts
  content: Add Message::timestamp() accessor
  status: pending
- id: header-mod
  content: 'Create chat_lines/header.rs: sender_of, header_line, Header, put_header, put_author_label'
  status: pending
- id: layout
  content: Carry sender and now in Layout, add header in Layout::block, strip it before streaming with Laid::pull_up
  status: pending
- id: cache
  content: Add sender/clock to ChatLineCache, refresh_headers per frame and time_due for visible rows
  status: pending
- id: app-wire
  content: Set coordinator sender in chat_line_cache, note_chat_times from rows.rs, take_chat_time_due in timed_steps
  status: pending
- id: tests
  content: Header cache tests and renderer test for header and live redraw
  status: pending
- id: verify
  content: fmt, clippy, crate tests, file-size check, changelog fragment
  status: pending
- id: ship
  content: Merge main, git_ship, report to COO2
  status: pending
---

# Sender and time header on coordinator messages

Put a subtle `@ CO1 · 3m ago` header line above each coordinator reply and each agent post in a channel's chat, with the relative time ticking live from the cached chat lines, redrawing only when a visible label actually changes.

## Todos

- [ ] Add short_relative_time and short_relative_time_changes with cut-off tests in aura-ui-widgets
- [ ] Add Message::timestamp() accessor
- [ ] Create chat_lines/header.rs: sender_of, header_line, Header, put_header, put_author_label
- [ ] Carry sender and now in Layout, add header in Layout::block, strip it before streaming with Laid::pull_up
- [ ] Add sender/clock to ChatLineCache, refresh_headers per frame and time_due for visible rows
- [ ] Set coordinator sender in chat_line_cache, note_chat_times from rows.rs, take_chat_time_due in timed_steps
- [ ] Header cache tests and renderer test for header and live redraw
- [ ] fmt, clippy, crate tests, file-size check, changelog fragment
- [ ] Merge main, git_ship, report to COO2

<!-- end of generated header: edit below -->

## How it works today

A channel's chat is the coordinator's conversation with the channel's posts merged in by time. Both the terminal UI and the desktop app draw it through `ChatLineCache` in `crates/ui/aura-ui-terminal/src/renderer/chat_lines/` (the desktop runs the same `App` and renderer in each tab, so no desktop-specific code is needed). Each block's lines are laid out once and kept until the block's revision changes. Agent posts already get a bare author label (`RE36 ↩`) from `put_author_label` in `layout.rs`. Coordinator replies have none.

Timestamps are already stored and survive reloads. A live `Message` is stamped when it is created, history is rebuilt with `tx.ts_ms` from the record (`record_loader/summary.rs`, `commands/turn.rs` calls `with_timestamp`), and posts carry `at_ms`. So no storage change is needed. The only new accessor is `Message::timestamp()` in `aura-ui-widgets`.

Both front ends already redraw an idle screen about once a second (`IDLE_FRAME` in `terminal/frames.rs`, `IDLE_REDRAW_TICKS` in the desktop shell). There is also a precedent for "redraw when a shown time turns over" in QUEUE (`take_channel_queue_time_due`), which this follows.

## Time formatting

I'll add `short_relative_time(then, now)` and `short_relative_time_changes(then, now)` to `aura-ui-widgets/src/components/relative_time.rs`, next to the existing long form. They reuse its `dated` and `until_midnight` helpers and are exported from `components/mod.rs`. Cut-offs:

| Age | Label |
|---|---|
| ahead of now, or under 10 s | `just now` |
| under a minute | `10s ago` … `55s ago`, in 5 s steps |
| under an hour | `1m ago` … `59m ago` |
| under 24 h | `1h ago` … `23h ago` |
| older, yesterday's date | `yesterday 14:32` |
| older, this year | `Nov 26, 14:32` |
| older, another year | `Nov 26 2023, 14:32` |

Times are shown in the user's local time zone. The "changes" function returns when the label next reads differently: the next 5 s step, minute or hour, or the next midnight once the label is a date. Seconds are counted in 5 s steps, so a fresh message changes 11 times in its first minute instead of 60.

## The header line

A new module, `chat_lines/header.rs`, owns the header:

- `sender_of(members, coordinator)` decides who a block is from. It only applies to a block of one assistant text message (`stream::is_reply`, not a boot console). It returns the post's author for an agent post, or the coordinator's label for a coordinator reply. User messages, user posts, agent step groups, notices and the terminal pane get no header. User posts keep their current `You` label.
- `header_line(sender, at, now, theme)` draws `@ CO1 · 3m ago`, entirely in `theme.colors.muted` with only the sender in bold, so it reads like the reply footer and doesn't compete with the text. It is not a prose row, so agent-code linking leaves it alone.
- `BlockLines` gains `header: Option<Header>`, where `Header` holds the sender, the sent time and `changes_at_ms`, the Unix ms when the label next changes.
- `put_author_label` moves into this module beside `put_header`, which inserts the header as line 0 and pushes rows down like the label does today.

Every coordinator text reply in the channel chat gets its own header, including short ones between step groups. That is the literal reading of "each message the coordinator sends". Agent posts show `@ RE36 ↩ · 2m ago` where they now show `RE36 ↩`.

## Wiring it into the cache without re-laying out

- `ChatLineCache` gets a `sender: Option<String>`, set by `set_sender` (it clears entries on change, as `set_agent_codes` does). It also gets a clock override that only tests set. `update` reads `Local::now().fixed_offset()` once per frame.
- `Layout` carries `sender` and `now`, so `Layout::block` (also when it runs on the rayon threads) adds the header after the body. A streaming reply continues from its previous lines, so `stream_body` first strips the old header with a new `Laid::pull_up(1)` in `stream/mod.rs`. A test checks that streamed lines still match a fresh layout.
- After the layout loop, `refresh_headers(now)` walks the kept blocks. Where `now_ms >= changes_at_ms` it only replaces line 0 and the new `changes_at_ms`. The body is never laid out again just because time passed. The per-frame cost is one integer comparison per block.
- `App::chat_line_cache` in `app/view_state.rs` sets the sender to the coordinator's code, or its name if it has no code, when the active agent coordinates the open channel (`coordinated_by`). If the coordinator is not among the members, it falls back to `coordinator`. Otherwise the sender is `None`.

## Redrawing only when a visible label changes

- `ChatLineCache::time_due(rows)` returns the earliest `changes_at_ms` among headers whose row falls in the rows on screen.
- `layout_rows` in `renderer/chat_panel/rows.rs` calls `app.note_chat_times(start..start + height)` once the scroll is known. That one new line keeps `rows.rs` under 500 lines. `note_chat_times` stores the result in a new `ChatView::time_due` field.
- `timed_steps` in `app/redraw.rs` calls `take_chat_time_due()`. When the due time has passed it clears it and asks for one redraw, and the next frame records the next due time. A chat that isn't drawn records nothing, so it causes no redraws, and headers scrolled off screen never wake the UI.

## Tests

- `relative_time/tests.rs`: labels at each cut-off (0, 9, 10, 14, 15, 59, 60, 3599, 3600, 86399 s, yesterday, earlier this year, another year, ahead of now) and the "changes" durations at each step.
- `chat_lines/header_tests.rs` (fixed clock): a coordinator reply starts with `@ CO1 · 3m ago`; user messages and step groups have none; an agent post gets the header and a user post keeps `You`. Moving the clock two minutes updates line 0 to `5m ago` without laying any block out again (checked with `take_notes`). A streaming reply with a header matches a fresh layout. `time_due` covers visible headers and ignores ones off screen.
- A renderer test in a new `renderer/tests/chat_headers.rs`: a channel chat loaded with a coordinator answer 3.5 minutes old shows `@ Coordinator · 3m ago` above it. A due time in the past makes one `tick` ask for a redraw and the next tick not.
- Existing tests that assert a post's label row (`renderer/tests/channels.rs`) should still pass, because the row still contains `RE36` and `↩`. Any fixed-row channel-chat assertion that shifts by the new line gets updated.

## Finishing

Run `cargo fmt`, then `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-widgets` and `cargo test -p aura-ui-terminal` in `repos/aura-harness`, and `bash scripts/check_file_size.sh`. Add `repos/aura-harness/changelog.d/sender-and-time-header-on-coordinator-me-rus222.md` (Added) and ship with `git_ship`, merging main first because RUS218 is also editing `crates/ui/`. Nothing on the hub or in persisted data changes, so the user only needs to rebuild and restart the terminal UI and desktop app; the local hub can keep running.
