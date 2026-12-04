---
name: HISTORY leaves out harness notices
overview: Make a channel's HISTORY tab list, count and summarize only the messages the user typed, by teaching the shared typed-message check to recognise harness notices through RUS264's `aura_ui::notice::readable`. Covers terminal and desktop (which paints the same list) and the session's summary requests.
created_at: 2026-12-03T05:31:32Z
author: cfa4bbd693f623e4696d59eba079499c76dd8e42b8c2b011312c4a60415241a8
model: claude/claude-opus-5-5
machine: aura-rus265-cfa4
todos:
- id: merge-264
  content: Merge origin/aura/readable-harness-notices-in-chat-rus264 into this branch
  status: pending
- id: filter
  content: Make is_typed_prompt reject harness notices via aura_ui::notice::readable; update docs
  status: pending
- id: tests
  content: Add tests in aura-ui, aura-ui-terminal (typed + renderer) and aura-app summaries
  status: pending
- id: changelog
  content: Write changelog.d entry
  status: pending
- id: checks
  content: Run fmt, clippy, tests and file-size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# HISTORY leaves out harness notices

Make a channel's HISTORY tab list, count and summarize only the messages the user typed, by teaching the shared typed-message check to recognise harness notices through RUS264's `aura_ui::notice::readable`. Covers terminal and desktop (which paints the same list) and the session's summary requests.

## Todos

- [ ] Merge origin/aura/readable-harness-notices-in-chat-rus264 into this branch
- [ ] Make is_typed_prompt reject harness notices via aura_ui::notice::readable; update docs
- [ ] Add tests in aura-ui, aura-ui-terminal (typed + renderer) and aura-app summaries
- [ ] Write changelog.d entry
- [ ] Run fmt, clippy, tests and file-size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Where HISTORY counts and lists messages

HISTORY has one data path, shared by both surfaces. `App::channel_history` in `crates/ui/aura-ui-terminal/src/app/apps/channels/history/mod.rs` builds the items: the user's channel posts, the user's `/plan` requests, and the messages typed to the coordinator, read from the coordinator's chat by `typed_items` in `history/typed.rs`. The item count is simply the length of that list (it drives the rows, the empty state, the day headings and scrolling). The terminal draws it in `renderer/channel_history.rs`; the desktop has no HISTORY code of its own and paints the same `ListView` (see `aura-desktop/src/shell/snapshot/panel_items.rs`), so a fix in the list fixes both.

The session side is `prompts_of` in `crates/surface/aura-app/src/event_loop/channels/summaries.rs`, called from `event_loop/agents/activate.rs`. It picks the coordinator's typed messages so a cheap model writes one-line summaries (previews) of the long ones for HISTORY.

Both sides decide "the user typed this" with `aura_ui::events::is_typed_prompt` (in `crates/ui/aura-ui/src/events/views/channels.rs`), which today only rules out empty text and inbox mail (`inbox::fold`). A harness notice (`Harness notice:\n...`) is a user-role message that is neither, so it is listed as typed, counted, and sent off for a model summary. The terminal's `is_typed` and the jump-to-message lookup `typed_message_block` go through the same check.

## The change

RUS264's branch `aura/readable-harness-notices-in-chat-rus264` is not on main yet, so the build first merges `origin/aura/readable-harness-notices-in-chat-rus264` into this branch to get `aura_ui::notice`.

Then `is_typed_prompt` also returns false when `crate::notice::readable(text)` is `Some`. That reuses RUS264's detection, no second copy: `readable` strips `HARNESS_LABEL` first and returns `None` without allocating for ordinary text. A coordinator's folded turn always opens with either a notice (caught by `readable`) or an inbox message (caught by `inbox::fold`), since the user's own messages never fold (`event_loop/gather.rs`), so folded turns drop out too. Notices are left out of HISTORY entirely rather than shown, so no readable rendering is needed there.

Doc comments are updated where they list what is not the user's: `is_typed_prompt`, `typed.rs` module docs and `is_typed`, and `prompts_of`. Nothing about what the coordinator receives, the record or the chat changes; this only filters what HISTORY lists, counts and asks summaries for.

## Tests

- `crates/ui/aura-ui/src/events/tests.rs`: extend `typed_prompts_leave_out_empty_text_and_inbox_mail` (renamed to mention notices) with a merge queue notice, a failed-merge notice, a labelled inbox message, and a folded turn of a notice plus an inbox reply joined by a blank line; all are not typed, while plain text still is.
- `crates/ui/aura-ui-terminal/src/app/apps/channels/history/typed/tests.rs`: a new test whose chat mixes typed messages with a queue notice and a folded notice turn; `typed_items` returns only the typed ones.
- `crates/ui/aura-ui-terminal/src/renderer/tests/channel_history_typed.rs`: a new test loading the `typed_app` conversation plus notices (including a folded turn); `listed` still has exactly the three user items, and the drawn rows contain neither `Harness notice` nor `Merge queue:`.
- `crates/surface/aura-app/src/event_loop/channels/summaries/tests.rs`: add a long notice and a folded notice turn to `the_coordinators_typed_messages_are_listed_under_their_prompt_key`, so no summary is asked for them.

## Finishing

Add `repos/aura-harness/changelog.d/history-tab-don-t-count-harness-notices-rus265.md` (a Fixed entry). From `repos/aura-harness`, run `cargo fmt --all -- --check`, `cargo clippy -p aura-ui -p aura-ui-terminal -p aura-app --all-targets -- -D warnings`, the tests of those three crates (`cargo test -p aura-ui`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-app summaries`), and `bash scripts/check_file_size.sh`. Then `git_ship`.
