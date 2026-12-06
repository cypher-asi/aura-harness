---
name: 'Chat: consistent spacing for tool rows'
overview: Tool rows (agent step groups, lone steps, and the other row blocks) start at the text's left edge and sit one blank line from the author's name, as they already do from the text before and after them. This holds in both the terminal chat and the desktop's native chat, and layout tests cover it.
created_at: 2026-12-05T04:32:27Z
author: c01f6430a515766d285d804bba3458f84f9861f0a956007a162d38983ee659a8
model: claude/claude-opus-5-5
machine: aura-rus448-c01f
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: token
  content: Add MESSAGE_GAP_ROWS to aura_ui::design, use it in block_gap, document it in design-system.md
  status: pending
- id: align
  content: Drop the activity INDENT, set LABEL_COLUMN to ICON_COLUMNS, update the activity tests
  status: pending
- id: gap
  content: Add the header gap for row blocks in header.rs, layout.rs, doc/mod.rs and source.rs (Element::Space)
  status: pending
- id: tests
  content: Add tool_rows_tests.rs, a doc outline test and a desktop pixel test
  status: pending
- id: fixups
  content: Fix tests broken by the row or indent shift; update STYLEGUIDE and the changelog fragment
  status: pending
- id: verify
  content: Run fmt, clippy, tests for aura-ui, aura-ui-terminal and aura-desktop, and the file-size check
  status: pending
- id: ship
  content: Ship with git_ship and report to COO2
  status: pending
---

# Chat: consistent spacing for tool rows

Tool rows (agent step groups, lone steps, and the other row blocks) start at the text's left edge and sit one blank line from the author's name, as they already do from the text before and after them. This holds in both the terminal chat and the desktop's native chat, and layout tests cover it.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Add MESSAGE_GAP_ROWS to aura_ui::design, use it in block_gap, document it in design-system.md
- [ ] Drop the activity INDENT, set LABEL_COLUMN to ICON_COLUMNS, update the activity tests
- [ ] Add the header gap for row blocks in header.rs, layout.rs, doc/mod.rs and source.rs (Element::Space)
- [ ] Add tool_rows_tests.rs, a doc outline test and a desktop pixel test
- [ ] Fix tests broken by the row or indent shift; update STYLEGUIDE and the changelog fragment
- [ ] Run fmt, clippy, tests for aura-ui, aura-ui-terminal and aura-desktop, and the file-size check
- [ ] Ship with git_ship and report to COO2

<!-- end of generated header: edit below -->

## How it works today

The chat is laid out once, in `aura-ui-terminal` (`renderer/chat_lines`). Each block is one message or a run of agent steps, and every block has one blank row above it (`ChatLineCache::block_gap`, 1 in the chat). When a block opens a group of one author's messages, `Layout::put_header` puts the name line (`RUS384 12:58 PM`) straight on top of the block's first line. The desktop's native chat gets the same blocks as a `ChatDoc` (`chat_lines/doc/mod.rs`). Text blocks become paragraphs, and step blocks become `Element::Mono` rows that are painted cell by cell under an `Element::Header`.

Two things make tool rows look out of place:

- **No gap under the name.** A block that opens on steps puts its summary row (`▸ Used 4 tools`, with its chevron icon) directly under the name. On the desktop the 16 px icon fills almost the whole 18 px row, so it sits right against the name. Elsewhere a tool row is always one blank line away from text, both before and after, because of the block gap.
- **A different left edge.** `renderer/activity/mod.rs` starts every step and group row with `INDENT` (two columns), so the chevron is two cells right of where text, the inbox headline and the working line start.

## The rule

A tool row is set off like a paragraph. It sits one chat gap (one row, or one line on the desktop) from whatever is above it, whether that is the name, text or other rows, and one gap from what follows. Its chevron starts at the text's left edge. Text keeps sitting directly under the name, as chat apps show it.

The gap comes from one new design token, `MESSAGE_GAP_ROWS = 1`, in `ui/aura-ui/src/design.rs`. `block_gap()` and the new header gap both use it, so there are no new magic numbers. The token gets a row in the Tokens table in `docs/design-system.md`, and the **Message row** entry gets a sentence about it.

## Changes

**Left alignment** (`renderer/activity/mod.rs`, `group.rs`)
- Remove `INDENT` and set `LABEL_COLUMN` to `crate::design::ICON_COLUMNS`. The marker then starts at column 0 and the label at column 2. The `5 steps` line, numbered steps and the `│` body rule follow, because they are all derived from `LABEL_COLUMN` and `body_indent`.
- `group_header_of` and `step_marker` drop the `INDENT` prefix.
- Update the expected strings in `renderer/activity/tests/*.rs`: each loses its two leading spaces. The boot console has its own `INDENT` and is not a tool row, so it stays as it is. The report will say so.

**Gap under the name** (`chat_lines/header.rs`, `layout.rs`, `doc/mod.rs`, `doc/source.rs`)
- `Header` records `gap: usize`, the blank rows put under its line, and gets a `rows()` method (1 + gap). `header::put_header` inserts the line and then `gap` blank lines, and moves laid content and toggles down by `rows()`.
- `Layout::put_header` sets the gap to `MESSAGE_GAP_ROWS` when the block is drawn as rows, and 0 otherwise. The test is `doc::role_of(members) == BlockRole::Rows`, the same one that makes the doc draw the body as `Element::Mono`. That covers step groups, lone steps, diffs and boot consoles. `role_of` becomes `pub(super)`.
- `stream_body` removes the header with `pull_up(header.rows())` instead of `pull_up(1)`.
- `BlockSource` gets `header_rows: usize`, filled from `laid.header` in `source.rs`, so the doc reads the gap from the layout rather than working it out again. `header_rows()` returns it, which keeps `body_rows` and `row_copies` correct. `build_block` pushes one `Element::Space` after the `Header` for each gap row, so the desktop paints the same one-line gap. The other `BlockSource` literals (in the doc, inbox and senders tests) set `header_rows`.
- I am leaving `chat_panel/*`, `app/sent_top*` and the desktop's `chat/scroll`, where RUS443 is working, unchanged. Row counting there already goes by `block.lines.len()`, so the extra row is picked up without changes.

## Tests

- New `chat_lines/tool_rows_tests.rs` (registered in `chat_lines/mod.rs`) works like a snapshot test: it lays out a channel chat on a fixed clock and compares every row of the chat, gaps included, as strings. It covers:
  - steps first, then text;
  - text, then steps, then text, alternating;
  - steps last, followed by the footer;
  - steps as the only content.

  Each case runs collapsed and expanded (`expand_all`). It also checks that every tool row's first character is at column 0, as text is, and that toggles still land on the summary row.
- A doc test in `doc/tests.rs` checks that a block opening on steps outlines as `header, space, mono` and a text block as `header, p`. It also checks that row copies still point at the right rows.
- A desktop test in `aura-desktop/src/chat/header/tests.rs` paints an agent chat whose reply opens on a step. It checks that the first tool row's top is one prose line below the name's line, the same as the gap between blocks. It also checks that the row starts at the name's left edge and that the first cell of the rows is the chevron, not a blank.
- Fix existing tests that break because of the extra row or the indent. Likely ones are `doc/tests.rs` (`[Header, Mono]` patterns), `header_tests.rs` row indexes and the desktop fold and pointer tests. Update an expectation only where it is purely about position.

## Shipping

Add `repos/aura-harness/changelog.d/<branch-suffix>.md` under "Changed". Update the chat-column sketch in `STYLEGUIDE.md` so steps start at the text's edge. Run `cargo fmt --all`, then `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui -p aura-ui-terminal -p aura-desktop`, and `bash scripts/check_file_size.sh`, all from `repos/aura-harness`. Then call `git_ship`. If RUS443 says they are touching any of these files, pull their branch's change first, or rebase onto main once theirs lands.
