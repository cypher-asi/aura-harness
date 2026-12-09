---
name: Show task title for spawned members
overview: Channel member rows on the right show the member's task title next to its code instead of the permanent agent's name, with a clean fallback, and the second row stops repeating the title.
created_at: 2026-12-09T06:47:15Z
author: 99a5b5e5c6de3d2276c2772380d5b43750e47e0b6fdd60af8eafa472ea3ba7e6
model: claude/claude-opus-5-5
machine: aura-rus771-99a5
todos:
- id: label
  content: Add channel_member_row_name with fallback and use it in MEMBERS, ARCHIVED, the name hit test and the active card heading
  status: pending
- id: second-row
  content: 'Second row: drop the rotation and fade, resting line says ✓ Done / Working… / Idle'
  status: pending
- id: tests
  content: Unit and render tests for the label and fallback; replace member_rotation tests; update goldens
  status: pending
- id: docs
  content: Update STYLEGUIDE, module docs and changelog entry
  status: pending
- id: ship
  content: fmt, clippy, tests, file size check, git_ship
  status: pending
---

# Show task title for spawned members

Channel member rows on the right show the member's task title next to its code instead of the permanent agent's name, with a clean fallback, and the second row stops repeating the title.

## Todos

- [ ] Add channel_member_row_name with fallback and use it in MEMBERS, ARCHIVED, the name hit test and the active card heading
- [ ] Second row: drop the rotation and fade, resting line says ✓ Done / Working… / Idle
- [ ] Unit and render tests for the label and fallback; replace member_rotation tests; update goldens
- [ ] Update STYLEGUIDE, module docs and changelog entry
- [ ] fmt, clippy, tests, file size check, git_ship

<!-- end of generated header: edit below -->

## Where the row is drawn

The desktop and the terminal both draw the right column from `aura-ui-terminal`: MEMBERS (`renderer/channel_side.rs`), its ARCHIVED rows (`renderer/channel_archive.rs`) and the active-members hover card (`renderer/channel_active_card.rs`). Today the first row's name is `channel_member_label`: the definition (`rust-engineer`), `subagent`, or the registry name (`rust-engineer #770`). The task title is already on every `AgentSummary` (`task`, `title`, `subtitle`), and `aura_ui::member_card::shown_title` already picks it, so no plumbing, stored record or protocol change is needed.

## The label rule

- Add `channel_member_row_name(member)` next to `channel_member_label` in `app/apps/channels/member_card.rs`: `shown_title(member)` (the handed task's title, else its own title, else its subtask), else `channel_member_label`. A programmed row (merge runner, supervisor) keeps its name, since its `title` is its status.
- MEMBERS rows, ARCHIVED rows and the name hit test (`channel_member_name_at`) use it. The swarm tree, the member card's `who` line and INFO's COORDINATOR row keep the agent name: those aren't member rows and the card already shows the title under it.
- A member without a title (still starting) falls back to its agent name, never an empty row. Long titles are cut by the existing row layout with `…`, the code kept at the right.
- The active-members card heading uses `shown_title` too, so it prefers the handed task's title like the rows.

## The second row

With the title on the first row, the second row no longer repeats it: while working it shows the step alone (the step/title rotation and its fade go, `now_line/rotation.rs`, `MemberLine::title`, `live_since`, `ListItem::second_fade`); at rest it says `✓ Done` for a finished task, else `Working…` or `Idle`. Archived rows say `Done` under the title.

## Tests and docs

- Unit tests for the label choice: task title wins, own title, subtask, blank title falls back to definition, subagent fallback, name fallback, programmed rows keep their name.
- Render tests: a member row shows `RUS…` plus the title and not `rust-engineer`; a long title truncates with `…` and keeps the code; a member with no title shows its agent name; a done member's second row says `✓ Done`.
- Replace `member_rotation` tests, update goldens with `AURA_UPDATE_GOLDENS=1` after reviewing the diffs, update `STYLEGUIDE.md` and module docs, add `changelog.d/` entry.

## Decisions

- The done mark moves to the second row (`✓ Done`) so the first row is the plain title.
- The coordinator and other non-spawned agents use the same rule: their name only changes when they have a title, as the assignment allows.
- The rotation is removed rather than left dead, since the title is now always visible.
