---
name: Right-align row codes
overview: Right-align the code column at the end of list rows (COO2, RUS376, MQ, SV) so every code ends at the panel's right inset, with a cloud icon kept snug against the code it belongs to. One shared layout change fixes both the terminal and the desktop, which paints the terminal's list view.
created_at: 2026-12-04T18:38:24Z
author: aa98155bfb86b9a0b7e930d3664de6b1f9e5a4457b4c1d050612e09e7c776fe5
model: claude/claude-opus-5-5
machine: aura-rus381-aa98
todos:
- id: start
  content: git_start_task for the right-align row codes task
  status: pending
- id: layout
  content: Move code padding to the front of AgentRowEnd (code_pad, code_cell, text) and draw it in end_spans
  status: pending
- id: docs
  content: Update doc comments (agent_row, item.rs, roster, row_badge, channel_side) and the STYLEGUIDE cloud bullet
  status: pending
- id: unit-test
  content: 'Unit test in agent_row.rs: codes of different lengths end at the same column, cloud snug'
  status: pending
- id: render-test
  content: 'Renderer test member_code_column.rs: COO2, RUS376, RE1, MQ, SV end in one column; cloud gap equal'
  status: pending
- id: desktop-test
  content: 'Desktop pixel test in list_rows.rs: code ink right edges within 2 px'
  status: pending
- id: checks
  content: cargo fmt, clippy -D warnings, tests for touched crates, file-size script
  status: pending
- id: ship
  content: changelog.d fragment and git_ship
  status: pending
---

# Right-align row codes

Right-align the code column at the end of list rows (COO2, RUS376, MQ, SV) so every code ends at the panel's right inset, with a cloud icon kept snug against the code it belongs to. One shared layout change fixes both the terminal and the desktop, which paints the terminal's list view.

## Todos

- [ ] git_start_task for the right-align row codes task
- [ ] Move code padding to the front of AgentRowEnd (code_pad, code_cell, text) and draw it in end_spans
- [ ] Update doc comments (agent_row, item.rs, roster, row_badge, channel_side) and the STYLEGUIDE cloud bullet
- [ ] Unit test in agent_row.rs: codes of different lengths end at the same column, cloud snug
- [ ] Renderer test member_code_column.rs: COO2, RUS376, RE1, MQ, SV end in one column; cloud gap equal
- [ ] Desktop pixel test in list_rows.rs: code ink right edges within 2 px
- [ ] cargo fmt, clippy -D warnings, tests for touched crates, file-size script
- [ ] changelog.d fragment and git_ship

<!-- end of generated header: edit below -->

## Where the codes are drawn

The rows in the screenshot are a channel's MEMBERS list in the right panel, drawn by `render_channel_members` in `crates/ui/aura-ui-terminal/src/renderer/channel_side.rs`. Each member row ends in `RowEnd::Code { code, column }`, where `column` is the widest code in the channel (`channel_archive::code_width`). Archived members and the channel's INFO use the same column. `ListItem::laid_out` in `src/view/item.rs` turns it into `AgentRowEnd::definition`, and `tree_row` / `end_spans` in `crates/ui/aura-ui-widgets/src/components/list_row.rs` draw it.

The left alignment comes from one place, `AgentRowEnd::code_cell` in `crates/ui/aura-ui-widgets/src/components/agent_row.rs`:

```rust
format!("{code}{} ", " ".repeat(pad))
```

The row end is laid out as the cloud column, then the time cell, then this code cell. So a short code like `MQ` starts where `RUS376` starts and stops four columns short of the edge.

The desktop does not lay these rows out itself. It paints the terminal's `PaneView` of the list. Only the name and second-row runs carry the content mark that switches to the proportional face, so codes stay monospace on the grid. Fixing the grid layout fixes the desktop too.

## The change

In `AgentRowEnd`, move the code column's padding from after the code to the front of the whole row end:

- `code_cell` becomes the code and its one trailing space, with no padding.
- A new `code_pad` returns the blanks that fill the code column up to its width. It is empty when there is no code column.
- `text` becomes `code_pad + cloud_cell + time_cell + code_cell`. The total width does not change, so the button hit-testing in `agent_button_start` and the narrow-row rule in `coded_if_room` behave exactly as before.
- `end_spans` in `list_row.rs` pushes the pad as a blank span on the row's fill, after any buttons and before the cloud column.

A cloud member's row then ends `…   ☁   MQ ` instead of `… ☁   MQ     `. The cloud sits the same distance from its code on every row, and every code ends one column in from the panel's edge, where the heading counts already end.

The shared code column is right-aligned everywhere it is used. That covers MEMBERS (active and archived), INFO's agent row, the roster's abbreviations and the bench's numbers. Rows without a code column (PROJECTS, times) are unchanged. Nothing else in the rows changes: names, badges, second rows, colors and hover fills stay as they are.

## Docs to update

- The `AgentRowEnd` doc comment in `agent_row.rs`, which says the code is left-aligned and padded.
- The `RowEnd::Code` doc in `view/item.rs`.
- The roster doc in `renderer/agents/roster.rs`, which says "left-aligned in a column as wide as the widest one".
- The `RowCloud` doc in `row_badge.rs` and the `channel_side.rs` module doc, where they describe the cloud's column.
- The **Cloud** bullet in `crates/ui/aura-ui-terminal/STYLEGUIDE.md`. Beside a code, the cloud now sits just left of the code rather than in one fixed column for the whole list. Beside a time (PROJECTS), the cloud column is unchanged.

## Tests

- A unit test in `agent_row.rs`: `AgentRowEnd::definition(30, (Some("MQ"), 6))` and the same with `RUS376` give texts of equal width that both end in the code plus one space. With `with_cloud(true)`, the blank cloud column comes right before the time blank and the code in both.
- A new renderer test module, `src/renderer/tests/member_code_column.rs`, registered in `renderer/tests/mod.rs`. It builds `#zode` with a coordinator coded `COO2`, a cloud member coded `RUS376`, a cloud member with a short code (`RE1`), and the two system members (`MQ`, `SV`). It renders with `render_buffer` and uses `find_cell` to check that every code's last cell is in the same column. It also checks that the cloud-to-code distance is the same on both cloud rows.
- A desktop pixel test in `crates/surface/aura-desktop/src/shell/snapshot/list_rows.rs`. It opens a channel whose members are coded `COO2`, `RUS376` and `MQ`, paints with `Shot::of`, and takes the ink blobs of the code columns. It asserts their right edges are within 2 px of each other. Left-aligned codes would differ by whole cells (about 30 px). If this proves too brittle to place, it can be dropped: the desktop paints the same grid the terminal test covers.
- Existing tests to re-run: `cloud_badges`, `system_members`, `roster`, `bench_rows`, `agent_codes`, `projects_and_agent_buttons`, `channel_archive` and `channel_info`. The one with an exact string, `"     REN3 "` in `projects_and_agent_buttons.rs`, has a code as wide as its column, so it does not change.

## Shipping

- Start with `git_start_task` ("right-align row codes").
- From `repos/aura-harness`, run:
  - `cargo fmt`
  - `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
  - `cargo test -p aura-ui-widgets -p aura-ui-terminal`
  - `cargo test -p aura-desktop` for the snapshot tests
  - `bash scripts/check_file_size.sh`
- Write `repos/aura-harness/changelog.d/<branch tail>.md`, then `git_ship`.
- This work stays out of the side-panel tab row code that RUS376 is editing (`tab_bar.rs` and the tab labels).

## Decisions

- **Every code column, not only MEMBERS.** The fix is in the shared code column, so the roster's abbreviations and the bench's numbers are right-aligned too. Each list keeps one consistent rule, and there is no alignment flag to carry.
- **The cloud follows the code.** On coded rows the cloud no longer holds one fixed column for the whole list. This reverses part of the earlier "clouds in one column" change, as COO2 asked, so a cloud never floats away from a short code. PROJECTS rows, which end in a time, keep their fixed cloud column.
